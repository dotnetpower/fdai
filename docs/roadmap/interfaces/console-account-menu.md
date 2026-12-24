---
title: Console Account Menu
---

# Console Account Menu

This document owns how the Rust Console (`fdai-console-v1`) shows the signed-in account in the
header: the account button and panel, the identity fields behind them, sign-out and account
switching, and the optional profile photo and organization name.

The menu is presentation only. It never grants a role, changes an authorization decision, or gives
the browser a cloud credential.

## Scope

| Portal element | Console behavior |
|----------------|------------------|
| Name, account, avatar | Shown from the verified sign-in. The avatar uses initials until a photo is available. |
| FDAI roles | Shown from the server's role decision. The Azure portal has no equivalent. |
| View account | Links to Microsoft My Account and to **Users and permissions** in Settings. |
| Sign out, use another account | Uses the platform sign-in endpoints. Hidden when the Console has none. |
| Other signed-in accounts | Not shown. That list belongs to the Microsoft sign-in session and is not readable by an application. |
| Switch directory | Not shown. The Console accepts one Entra tenant. |

## Identity projection

`GET /api/v1/auth/self` stays the only source for the menu and stays `no-store`. It adds these
display fields without changing the existing ones:

| Field | Source | Absent when |
|-------|--------|-------------|
| `principal.display_name` | `name` claim of the verified token, or the local Azure CLI user | The claim is missing, too long, contains control characters, or repeats the username |
| `principal.tenant_id` | `tid` claim of the verified token, or the local Azure CLI user | The claim is missing |
| `session.source` | `entra`, `azure-cli`, or `local-dev` | Never |
| `session.interactive` | `true` only when the platform sign-in endpoints are in front of the Console | Never |
| `session.switch_account_url`, `session.end_session_url` | Fixed same-origin paths | `session.interactive` is `false` |

Rules:

- The server reads the claims only from a token that already passed verification. It never reads
  the raw platform header for display.
- The internal sign-in assertion carries `name` and `tid` as extra claims. No verifier uses them
  for a role, group, or tenant decision.
- A missing value stays missing. The menu falls back to the username or to initials and never
  invents a name.
- When the request fails, the menu says that the account could not be checked. It does not show a
  previous account.

## Organization name

`tid` gives a tenant ID, not a readable name. Two sources can supply the name:

| Option | Permission | Assessment |
|--------|------------|------------|
| A. Azure Resource Manager `GET /tenants` | No Microsoft Graph permission. The response documents `displayName` and `defaultDomain`. | **Selected.** It needs no admin consent. Microsoft does not state how it behaves for a managed identity, so one live check is required first. |
| B. Microsoft Graph `GET /organization` | Application permission `Organization.Read.All` with admin consent | Fallback when A returns no name for the managed identity |

The Console reads the entry whose tenant ID equals the verified `tid`, keeps it in memory for 24
hours, and shows the tenant ID when no name is available.

## Profile photo

### Options

| Option | Permission | Secret or storage | Assessment |
|--------|------------|-------------------|------------|
| A. Console managed identity reads Graph | Application permission `ProfilePhoto.Read.All`, admin consent | None | **Selected.** Smallest deployment change and no token reaches the browser. The identity can technically read every user's photo, so the server limits it to the caller. |
| B. Token store and the user's own token | Delegated `User.Read` | Private Blob container, a SAS secret, and an on-behalf-of exchange | Rejected. The stored token targets the FDAI API, not Graph. The deployment keeps the token store off because storage policy can block it. |
| C. Browser requests a Graph token | Delegated `User.Read` | None on the server | Rejected. It adds an authentication library and puts a Graph token in the browser. |

`User.Read.All` also allows photo reads, but it exposes full profiles. Use `ProfilePhoto.Read.All`.

### Server contract

`GET /api/v1/auth/self/photo` accepts no user, tenant, or size parameter.

- It requires a verified human identity with an FDAI role. It stays outside the public path list.
- The Graph path uses only the caller's verified object ID, after a UUID format check.
- It requests the fixed `96x96` size, with a 3-second timeout and a 256 KiB limit.
- It returns only JPEG or PNG, checked by file signature, with `nosniff` and `private, no-store`.
- It keeps at most 256 entries in memory: one hour for a photo, ten minutes for "no photo" or a
  failure. It writes nothing to the database, log, or audit record.
- Every failure returns `204`, and the menu keeps the initials.

## Deployment change

Both features are off by default and independent of sign-in. Turning them on or off never changes
the Easy Auth configuration.

| Item | Change |
|------|--------|
| Setting | `FDAI_CONSOLE_ACCOUNT_PHOTO=graph` and `FDAI_CONSOLE_ORG_NAME=arm` on the Console workload |
| Entra | One app role assignment of `ProfilePhoto.Read.All` to the Console managed identity |
| `deploy-console-azure.sh` | Opt-in flag that checks the assignment, creates it when the deployer is allowed to, and otherwise prints the existing privileged handoff block |
| `update-console-azure.sh` | Keeps both settings and reports a missing assignment as drift |
| Network | Outbound HTTPS to Microsoft Graph and Azure Resource Manager. A blocked route keeps initials and the tenant ID. |
| Sovereign clouds | Graph and Resource Manager hosts come from the active Azure cloud, never from a request |

An administrator who can consent to Graph application permissions runs the assignment once:

```bash
GRAPH_SP_ID=$(az ad sp show --id 00000003-0000-0000-c000-000000000000 --query id -o tsv)
ROLE_ID=$(az ad sp show --id "$GRAPH_SP_ID" \
  --query "appRoles[?value=='ProfilePhoto.Read.All' && contains(allowedMemberTypes, 'Application')].id | [0]" -o tsv)
az rest --method POST \
  --uri "https://graph.microsoft.com/v1.0/servicePrincipals/$CONSOLE_IDENTITY_OBJECT_ID/appRoleAssignments" \
  --body "{\"principalId\":\"$CONSOLE_IDENTITY_OBJECT_ID\",\"resourceId\":\"$GRAPH_SP_ID\",\"appRoleId\":\"$ROLE_ID\"}"
```

Managed identity tokens are cached, so a new or removed permission can take up to 24 hours to apply.

**Rollback:** remove the two settings, then delete the app role assignment. The menu returns to
initials and the tenant ID without a new image.

## Rollout

1. Ship the menu with the claims that sign-in already provides. No new permission is needed.
2. After approval, check on the development installation that `GET /tenants` returns a name for the
   Console managed identity. Choose option B only if it does not.
3. Add the photo and organization adapters, off by default, with tests that use a local HTTP fixture.
4. Add the deployment flag and the handoff text. Then enable both on the development installation.

## Related docs

| To learn about | Read |
|----------------|------|
| Role model and access requests | [User RBAC and identity](user-rbac-and-identity.md) |
| Console modules | [Operator Console module map](operator-console-module-map.md) |
| Delivery state and remaining work | [Console Account Menu implementation ledger](../../roadmap-implementation/interfaces/console-account-menu.md) |
