---
title: User RBAC and Entra Identity
---
# User RBAC and Entra Identity

People sign in to FDAI with Microsoft Entra ID, and an app role in their token decides what they may do. This
document describes the roles, the sign-in, and the checks in the Rust code. It is authoritative for human
identity. Identities of services are in [Security and Identity](../architecture/security-and-identity.md).

> **Two separate questions.** RBAC says what a person may do. The
> [stewardship of agents](agent-stewardship-and-handover.md) says who answers for an agent, and grants no
> right by itself. The same is true for the [human report line](human-report-lines-and-approval-routing.md).

> **Customer-agnostic.** Group names, app names, and IDs are placeholders. A fork supplies the real values
> through configuration ([generic scope](../../../.github/instructions/generic-scope.instructions.md)).

**Target and present code**: a section with *Target* in its title describes a design that isn't built.
Everything else is in the code. The main sources are
[`auth.rs`](../../../crates/adapters/fdai-http-runtime/src/auth.rs),
[`access_gate.rs`](../../../console_rs/src/access_gate.rs), and
[`mutation_auth.rs`](../../../console_rs/src/mutation_auth.rs).

## 1. Design Principles Recalled

1. **Nobody approves their own request.** The Console, Core, and the executor each compare the person who asked
   with the person who approves.
2. **Approval isn't execution.** People decide. Only the isolated executor changes a customer resource for an
   approved action, with its own managed identity.
3. **Roles come from the verified token.** A browser can't send a role, and a stored record can't raise one.
4. **The Console has two paths of its own.** It installs the observer of a private AKS cluster and creates
   model deployments. An Owner plans and applies these, also alone. The emergency stop blocks both.

## 2. Role Model (4 tiers + Break-Glass)

| # | Role | Suggested Entra group | May do |
|---|------|-----------------------|--------|
| 1 | **Reader** | `fdai-readers` | See every screen of the edition, and ask questions in chat |
| 2 | **Contributor** | `fdai-contributors` | Reader, plus record work, request changes, and maintain rules |
| 3 | **Approver** | `fdai-approvers` | Contributor, plus decide on requested changes and exemptions |
| 4 | **Owner** | `fdai-owners` | Approver, plus the emergency stop, real changes for an action type, and settings |
| - | **Break-Glass** | `fdai-break-glass` | Nothing in the Console today. The role is known, but it opens no page and no API. |

- **Several roles.** The highest role of a person counts. The rule against self-approval still applies.
- **Break-Glass is no Owner.** The Console refuses to assign or request this role. No activation, expiry, or
  alert exists for it, so an emergency needs a person with the Owner role.
- **PIM is optional.** Entra Privileged Identity Management can guard the groups. FDAI reads only the token.

## 3. Persona → Action Matrix

| Action | Reader | Contributor | Approver | Owner |
|--------|:------:|:-----------:|:--------:|:-----:|
| View screens and ask questions in chat | yes | yes | yes | yes |
| Start an incident, and record work on it | | yes | yes | yes |
| Turn an alert into an incident, or mark expected work | | yes | yes | yes |
| Request a change of a resource | | yes | yes | yes |
| Turn a rule on or off, or register a candidate rule | | yes | yes | yes |
| Register a repository and request a code scan | | yes | yes | yes |
| Approve or reject a requested change | | | yes | yes |
| Grant or end an exemption, or activate a candidate rule that another person registered | | | yes | yes |
| Set the steward of an agent, and manage scheduled reports | | | yes | yes |
| Use the emergency stop, and turn on real changes for an action type | | | | yes |
| Set budgets, service objectives, and Python tasks | | | | yes |
| Activate or withdraw a rule that the agents learned | | | | yes |
| Change runtime settings, model deployments, and cluster observers | | | | yes |
| Record who should have which role | | | | yes |

- **Exemptions need one person today.** An Approver or Owner grants an exemption alone and is recorded as the
  person who approved it. The review by a second person in section 5 is a target.
- **Lite edition.** This edition has no approval queue, because it can't change a resource.
- **Shared control token.** Services sign their calls to each other with `FDAI_OPERATOR_CONTROL_TOKEN`. The
  Console refuses this token for an approval, an exemption, and the activation of a candidate rule. For its
  other writes, a caller that holds the token passes every role check and is recorded as `service:<name>`. Keep
  it in Key Vault and never give it to a person.

## 4. Entra ID Artifacts

### 4.1 Target App Registrations

An installation uses **one** single-tenant app registration for the Console and its API. The
[installer](../../../scripts/deployment/azure/deploy-console-azure.sh) creates it, turns on ID tokens, and
declares the four everyday app roles. It then assigns the Owner role to the person who installs. If Entra
refuses one of these steps, the installer prints the commands for an administrator.

**Target**: separate registrations for the browser app, the API, and an approval bot. The
[Entra runbook](../../runbooks/entra-app-registration.md) describes them. They matter once a separate browser
app or approvals in Teams exist. Neither exists today.

### 4.2 Security Groups (slots)

FDAI needs no group. A person can hold an app role directly or through a group. Services also accept these group
IDs as a fallback, for a token without an app role:

| Role | Setting |
|------|---------|
| Reader | `FDAI_RBAC_READERS_GROUP_ID` |
| Contributor | `FDAI_RBAC_CONTRIBUTORS_GROUP_ID` |
| Approver | `FDAI_RBAC_APPROVERS_GROUP_ID` |
| Owner | `FDAI_RBAC_OWNERS_GROUP_ID` |
| Break-Glass | `FDAI_RBAC_BREAK_GLASS_GROUP_ID` |

Two roles can't share one group. The names in this document are a suggestion, because only the ID counts.

### 4.3 Conditional Access

FDAI creates and checks no Conditional Access policy. An administrator of the tenant should set these:

| People | Requirement |
|--------|-------------|
| Approvers and Owners | Phishing-resistant MFA, such as FIDO2 or Windows Hello for Business. No text messages. |
| Owners | Also a compliant or hybrid-joined device |
| Break-Glass | A dedicated account with a hardware key, a named location, and an alert for each sign-in |
| Everyone | No legacy authentication |

### 4.4 App Roles (token surface)

The `roles` claim carries `Reader`, `Contributor`, `Approver`, or `Owner`. App roles have three advantages:

- **Same value in every tenant.** A group ID differs per tenant, an app role doesn't.
- **No overage.** A person in many groups loses the `groups` claim but keeps `roles`. FDAI refuses a token that
  hides its groups and has no app role.
- **Limited to this app.** The role means nothing for another application.

A service may call FDAI with its own identity only if its token holds exactly the Reader role and no group.

## 5. Governance Action Enforcement (CI + CODEOWNERS)

Changes to rules in the repository go through pull requests. [`CODEOWNERS`](../../../.github/CODEOWNERS) assigns
the protected paths to one owner team. The parts below are a target.

### 5.1 Target CODEOWNERS (single approver group, path-based reviewer count)

One approver group reviews the catalog, and the content of a change decides how many people have to agree:

| Change | Approvals |
|--------|-----------|
| Text of a rule or a rule set, or a parameter without a promotion | **1** |
| Promotion from audit to deny or remediate | **2** |
| New or renewed exemption, or an override | **2** |
| Change of an approval route | **2** |

### 5.2 Target CI Checks (upstream-provided, fork-configured)

- **The author isn't the approver.** Compare the Entra object IDs of the author and of each reviewer.
- **The author has the role.** The draft records that its author is at least a Contributor.
- **A reason is present.** A change that needs two approvals has a written reason.
- **The approval fits the commit.** A new commit after an approval asks again.

No CI job makes these checks today.

### 5.3 App-Level Justification (runtime human approval)

An Approver or Owner decides in the Console and writes a reason of 5 to 2,000 characters. The Console takes the
person from the verified sign-in and stores the first decision. Core checks again before anything happens:

- The person who asked is somebody else.
- The question hasn't expired. The default is 72 hours, and an owner can set 1 to 72 hours.
- Enough different people agree. An irreversible action needs two, and the risk table can ask for two.
- The risk table doesn't forbid the action.

## 6. Target Identity Flow: Console → Draft PR → Audit

**Target**: a person writes a draft of a governance change in the Console, and a GitHub App opens the pull
request. The commit names the Entra object ID of the person, so CI can apply section 5.2. The Console never
holds a GitHub token of a person. None of this is built. Today people open pull requests in GitHub, and
Console changes to rules and exemptions are stored in PostgreSQL with an audit entry.

![6. Target Identity Flow: Console → Draft PR → Audit. The main stages are Sign in (MSAL, PKCE), Draft change (JSON) + access_token, Validate token, extract roles claim, schema-check, CI-dryrun, createPR(branch, patch, meta{entra_oid, upn, role, ts, sig}), Signed commit (author=github-app, / trailer: Entra-Author-OID: ), append(actor=entra_oid, action=draft-pr-create, / pr_url, correlation_id).](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-01.en.svg)

## 7. ChatOps Human Approval Flow

People approve in the Console only. Slack and Teams receive messages, and a click on an approval button in Slack
gets the answer to decide in the Console. The decision goes from the Console to Var in Core, and Thor continues
only with a valid approval. [Channels and Notifications](channels-and-notifications.md) owns the channels.

**Target**: an approval in Teams or Slack that proves the same identity as the Console. The diagram shows it.
The group name `aw-approvers` in it is the older name of `fdai-approvers`.

![7. ChatOps Human Approval Flow. The main stages are HIL request (action_hash, idempotency_key, ttl), Adaptive Card (Teams SSO), approve / reject + justification, POST /approvals (SSO on-behalf-of), Verify approver OID ∈ aw-approvers, / action_hash matches pending, / approver OID ≠ action originator OID, decision + audit entry (correlation_id), (approved) execute.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-02.en.svg)

An approval in a channel needs a token of the person for the FDAI API, a check of the action that was shown, and
the same rules as section 5.3. A click without this proof must never count.

## 8. Audit Correlation

| Source | What it records |
|--------|-----------------|
| Entra sign-in log | Who signed in, how, and from where |
| Audit chain of FDAI | The request, the decision with its reason, the change, and the effect, with one correlation ID |
| GitHub | Author, reviewers, and checks of a catalog change |

The audit chain stores the actor of each decision. Entra and GitHub don't know the correlation ID of FDAI, so
a person joins them by time and account.

## 9. Fork vs Upstream Split

| Item | Upstream | Fork |
|------|:--------:|------|
| Roles, token checks, and the rule against self-approval | yes | No change |
| Installer that creates the app registration | yes | Tenant, names, and the first Owner |
| Group slots | yes | Group IDs, if it uses groups |
| Conditional Access | Requirements only | The policies |
| Review rules for the catalog | Target in section 5 | Names of the teams |

## 10. Sign-In Flow Reference

### 10.1 Console - platform sign-in

On Azure Container Apps, the platform signs people in before a request reaches the Console (Easy Auth). The
Console holds no token in the browser.

- **Trust.** The Console reads the platform header only when `FDAI_CONSOLE_V1_TRUST_EASY_AUTH` is on. It turns
  the header into an assertion that is valid for 60 seconds and signed with `FDAI_EASY_AUTH_ASSERTION_KEY`.
- **No session.** A page sends the person to the sign-in. An API answers `401` with the sign-in address.
- **Sign-out.** The Console uses the sign-out of the platform.
- **AKS.** The installer adds no sign-in. By default the Console is reachable only inside the cluster, and it accepts
  only a bearer token. An installation on AKS needs its own HTTPS ingress that signs people in and passes the token.
- **No sign-in configured.** A local Console opens without a sign-in. Requests that change real resources are
  still refused.

The diagram shows the earlier flow of a browser app. In the present flow, the platform takes the place of the
browser app and its token requests. The checks of Entra and of the API are the same.

![10.1 Console (SPA) - OIDC + Authorization Code with PKCE. The main stages are navigate https://console./, /authorize (client_id=spa, scope=api:///access + openid, / response_type=code, PKCE), sign-in prompt, credentials, Conditional Access evaluate / (approvers/owners → phishing-resistant MFA), MFA challenge (if triggered), FIDO2 / WHfB response, /callback?code=..., /token (code + PKCE verifier), id_token + access_token(aud=fdai-api client ID) + refresh_token, GET /me + Authorization: Bearer, verify signature (JWKS), aud, iss, exp; / extract oid, upn, roles.](../../diagrams/generated/fdai-roadmap-interfaces-user-rbac-and-identity-03.en.svg)

### 10.2 API Token Validation

An API checks each bearer token and refuses it when one check fails:

1. **Signature** with RS256 and the keys of the tenant. FDAI keeps the keys for one hour.
2. **Audience** equals `FDAI_API_AUDIENCE`, with or without the `api://` prefix.
3. **Issuer** belongs to the tenant. Tokens of version 1 and version 2 are accepted.
4. **Lifetime** with a tolerance of 60 seconds.
5. **Identity**: the `oid` claim is present. Names and mail addresses never identify a person.
6. **Role** from `roles`, or from the group slots when `roles` is empty.

| Setting | Required | Purpose |
|---------|:--------:|---------|
| `FDAI_ENTRA_TENANT_ID` | yes | The single tenant of the installation |
| `FDAI_API_AUDIENCE` | yes | Client ID of the app registration |
| `FDAI_ENTRA_ISSUER` | no | Another issuer |
| `FDAI_ENTRA_JWKS_URI` | no | Another address for the keys, for example in a sovereign cloud |

Without the required settings, an API answers `401` to everything.

### 10.3 First Sign-In (unassigned users)

A person with a valid Entra account and no FDAI role gets no data. A page leads to the screen
**Access required**, and an API answers `403` with `no_fdai_app_role`. Section 11.3 says how to ask for access.
FDAI never gives a role by itself.

### 10.4 ChatOps (Teams) Sign-In

Not built. Teams receives messages through a webhook and signs nobody in. The target in section 7 needs a bot and
an exchange of the Teams token for a token of the FDAI API.

### 10.5 Guest (Entra B2B) Users

A guest has an object ID in the tenant, so FDAI treats guests like members. FDAI doesn't check whether an account is
a guest. An administrator should therefore follow this policy:

- Give guests the Reader role, and Contributor only with a reason.
- Never give guests the Approver, Owner, or Break-Glass role.
- Apply the same Conditional Access policies to guests.

### 10.6 Programmatic Access (local dev, CI)

People never get a permanent password or token of FDAI.

| Mode | Settings | Result |
|------|----------|--------|
| Azure CLI session | `FDAI_OPERATOR_API_LOCAL_AZURE_CLI` and `FDAI_OPERATOR_API_LOCAL_AZURE_CLI_CONFIRM` | The signed-in CLI user as Contributor, only on this computer. `FDAI_OPERATOR_API_LOCAL_AZURE_CLI_ROLE` can name `approver` or `owner` instead |
| Development mode | `FDAI_OPERATOR_API_DEV_MODE` | Every role without a sign-in |
| Browser tests | `FDAI_E2E_BEARER` | Every role for the holder of this token |

All three need `RUNTIME_ENV=dev`, and a deployment must never use them. CI signs in to Azure with
workload identity federation and holds no secret of a person.

### 10.7 Break-Glass Sign-In

Keep one emergency account in Entra with a hardware key and an alert for each sign-in, as
[Security and Identity](../architecture/security-and-identity.md) says. In FDAI this account needs the Owner role
to act, because the Break-Glass role grants nothing today. **Target**: an activation with an incident, a reason, and
an expiry that ends by itself.

## 11. Console Settings and Access Requests

### 11.0 Edition parity

Every built-in edition and every role template includes the menu for users and permissions. A test of the
[menu catalog](../../../config/console-menu-catalog.json) refuses an edition without it.

| Question | Rule |
|----------|------|
| Why does Lite need it? | A new person can ask for access in every edition, so an Owner needs a place to answer. |
| What does Lite still exclude? | The approval queue and every change of a resource |
| Custom templates | A custom template can leave the menu out. The request for access stays available. |

### 11.1 IAM projection

**Settings** > **Users and permissions** shows three things: your verified account, the identities of the
deployment with their Azure roles, and the roles that Owners recorded.

> **A saved role only limits.** A person has the lower of the role in Entra and the role that an Owner saved here.
> After an Owner removes the role, the person has no access at all, even with a role in Entra. A saved role never
> gives more than Entra, because anybody who could write to the database would otherwise become an Owner.

- [`access_limits.rs`](../../../crates/adapters/fdai-http-runtime/src/access_limits.rs) applies the saved roles where
  a sign-in becomes a person, so the Console, the Operator, and Core use the same rule. A change applies at once in
  the Console that saved it, and within 15 seconds elsewhere. No new sign-in is needed.
- The newest decision about a person counts, whether it was saved by object ID or by email.
- An approved access request ends a limit below the approved role.
- Nobody changes or removes the own role. The Owner who makes a change therefore stays an Owner.
- When a service starts and can't read the saved roles, everybody can only read until it can. When the database
  fails later, the last known roles stay in force.
- Records of a version before this rule change nothing. The screen says so, and saving the role again applies it.
- A role of a group or of one resource group is only a record. Entra sets the role of a group.
- Slack and Telegram follow the same records
  ([`chat_access.rs`](../../../services_rs/operator-service/src/chat_access.rs)). A removed person gets no answer
  there, and only a Contributor or higher acknowledges an alert in Slack. The Operator knows a Slack person from
  `FDAI_SLACK_PRINCIPAL_MAP_JSON` and a Telegram chat from the person who connected it, by object ID or email. A
  Telegram chat that was connected before this rule has no known person, so it keeps its answers.
- FDAI can't take a person out of a channel or off a mailing list. After a removal the screen lists the places
  where the person can still see something, and says when it can't tell.
- Not covered: a local Console that uses the `az login` session, requests with the shared control token, and a
  live stream that is already open.

### 11.2 Governed request flow

- A Contributor or higher can request a role for another person, with a reason.
- An Owner approves or rejects. Nobody can decide on their own request.
- Break-Glass can't be requested or assigned. An Owner can't change their own role, and the last
  recorded Owner can't be revoked.
- After an approval, an administrator assigns the app role in Entra if the person has none. FDAI has no permission
  to do it.

### 11.3 First sign-in without a role

The screen **Access required** shows the account and sends one request for the Reader role. The Console takes the
person from the token, so nobody can ask for someone else or for a higher role there. One open request per person
is kept. An Owner sees it in the same menu and answers it. The person then needs the app role in Entra, as
section 11.2 says.

### 11.4 Ownership handover authorization and readiness

An Approver or Owner sets the steward of an agent. The assignment shows who is responsible. It grants no role
and never replaces an approval, and no agent reads it when it asks for a decision. The rules are in
[Agent Stewardship and Handover](agent-stewardship-and-handover.md).

### 11.5 Finding a person or a group

Every field that asks for a person uses one search: roles, agent owners, access requests, mail recipients, report
recipients, and incident owners. Two characters of a name, an email, or a sign-in name are enough. The Console
stores only the person that somebody chooses, by object ID for roles, owners, and requests. It keeps the search
text and the other results out of the database and the log.

| Source | Needs |
|--------|-------|
| People in the access records of this Console | Nothing |
| Everybody in Microsoft Entra ID | Microsoft Graph application permission `User.ReadBasic.All` on the Console managed identity |
| Groups in Microsoft Entra ID | `Group.ReadBasic.All` on the same identity |
| The names behind Azure role assignments on the ontology screen, and of accounts in the operations and security report and in the alerts by work | The same two, and `Application.Read.All` for apps and managed identities |
| Whether the creator of a report schedule was deleted | `User.ReadBasic.All` and `Application.Read.All`, because an ID can belong to either |
| Whether that account is disabled | `User.Read.All` for people, `Application.Read.All` for apps |

These permissions are read-only and need an administrator. FDAI never requests or grants them by itself. Without
them, on a blocked network, or without an Azure sign-in, the list says why it is incomplete, and an email or an
object ID can still be typed. A local Console searches with the `az login` session.

- Microsoft Graph finds the start of a word and not the middle. In a directory of up to 999 people, the
  Console also compares the middle and keeps that list in memory for two minutes.
- The email of a guest is the address of the guest and not the `#EXT#` sign-in name.
- The name in an access request comes from the directory and not from the request, so nobody can ask under a wrong name.
- A role assignment holds only the object ID of a user, group, app, or managed identity. The Console asks Microsoft
  Graph for the names, keeps them in memory for ten minutes, and never stores them. An ID that the directory does not
  hold is shown as a principal that was not found. A name that could not be read is shown as unread with the reason.

## 12. Open Decisions

- [ ] Whether the Console should assign app roles in Entra, so that an Owner can also raise a role here.
- [ ] Whether an exemption needs a second person in the Console, as section 5.1 asks in the repository.
- [ ] Whether one Owner may still approve an own plan for an observer or a model deployment.
- [ ] How the emergency account acts in FDAI, and how its access ends.
- [ ] How long a Console session may last. Suggested in Conditional Access: 24 hours at most.

## Related docs

| To learn about | Read |
|----------------|------|
| What is built and what is open | [Implementation ledger](../../roadmap-implementation/interfaces/user-rbac-and-identity.md) |
| Identities of services | [Security and Identity](../architecture/security-and-identity.md) |
| Setup in Entra | [Entra App Registration](../../runbooks/entra-app-registration.md) |
| Channels and messages | [Channels and Notifications](channels-and-notifications.md) |
| Which change needs whom | [Risk Classification](../decisioning/risk-classification.md) |
