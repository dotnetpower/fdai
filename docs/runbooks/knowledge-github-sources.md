# Connect a GitHub knowledge source

FDAI has two ways to read a repository. They keep separate records and do not change each other.

| Way | Where | What it gives |
|-----|-------|---------------|
| Read documents for the AI chat | Operations Console, Governance > Code Repositories | Markdown documents of GitHub, GitLab, and Azure DevOps repositories, searchable in the AI chat |
| Record a verified source | Knowledge > GitHub | One GitHub repository with its exact commit and README digest, not searchable |

## Read documents for the AI chat

1. For a private repository, an administrator first saves a read-only token under Settings >
   Runtime Environment. The token is stored as a secret and is never shown again. A public
   repository needs no token.
2. Open Governance > Code Repositories and select **Connect a repository**. Only an Owner can do this.
   Enter the name or browser address, and optionally a folder and a branch.
3. FDAI reads the repository first and connects it only when the read succeeds. It then reads
   again every 6 hours. **Read again now** in the repository details does it at once.

FDAI reads up to 40 Markdown documents of 256 KB each per repository and up to 12 repositories.
It only reads, never writes to the repository, and starts no code-security scan. Edit the documents in
the repository, because the Console refuses changes to them. When a later read fails, the documents
of the last successful read stay in use and the screen shows the reason. Disconnecting removes the
documents from the AI chat.

For a company GitHub or GitLab server, set `FDAI_REPOSITORY_GITHUB_API` or
`FDAI_REPOSITORY_GITLAB_API` to its https API address. The tokens are
`FDAI_REPOSITORY_GITHUB_TOKEN`, `FDAI_REPOSITORY_GITLAB_TOKEN`, and
`FDAI_REPOSITORY_AZURE_DEVOPS_TOKEN`.

The rest of this page is about the verified source in Knowledge > GitHub.

## Record a verified source

You can connect one GitHub repository as a verified, read-only knowledge source in Knowledge >
GitHub. Connecting does not authorize a code-security scan, repository writes, or searchable
document ingestion.

## Design at a glance

The Owner submits a typed connection request through the existing repository-change outbox.
Core validates repository metadata, an exact commit, and bounded README bytes through GitHub's
API before storing source provenance. The same repository identity can later receive a separate
Owner scan permission. Operator reads the durable record and never holds GitHub credentials.

## Authority review

Repository registration records an identity; it is not, by itself, a verified knowledge
connection or scan consent. Connecting or disconnecting does not change runtime selection,
Incident creation, approval, or managed-resource write authority.

The initial proposal reused registration, which enables scanning. That would incorrectly turn
knowledge read access into scan consent. The revised contract creates a disabled registration
for a new knowledge source. Connecting an existing registration preserves its independently
granted scan permission. Disconnecting knowledge only revokes knowledge access, not separately
granted scan permission. A source cannot silently change its repository or credential reference.

Both connect and disconnect require an authenticated Owner and an expected repository revision.
Operator checks submission authority, and Core rechecks Owner authority before applying the request.
The Console uses `/iam/self` roles for the current signed-in principal, not SPA ID-token roles.
A failed IAM read or a different principal keeps connection controls closed.
Revision checks, safe-to-retry request identity (idempotency), and atomic state plus audit protect
connection changes. Failed provider validation leaves the prior record unchanged. A queued
request is not a verified connection; use Refresh to read the applied state.

## Configure access

- **Public access:** Select anonymous public access. FDAI does not acquire or borrow a configured
  token and refuses a provider response identifying the repository as private.
- **Private access:** Select the deployment GitHub App reference. Configure the existing
  `FDAI_GITHUB_APP_CLIENT_ID`, `FDAI_GITHUB_APP_INSTALLATION_ID`, and
  `FDAI_GITHUB_APP_PRIVATE_KEY` through deployment-owned secret injection. Never enter these keys in
  the Console. The token provider requests one repository with `contents: read` and
  `metadata: read`; a compatibility `FDAI_GITOPS_TOKEN` is not accepted for this connection.
- **Provider origin:** The adapter uses `FDAI_GITOPS_API_BASE`, or GitHub's API by default.
  Requests have a total deadline, per-request timeout, response-byte bounds, and no redirects or
  automatic retries. Rate limits, authorization failures, malformed responses, and missing
  README content produce an explicit failed request.

## Connect and reuse

1. Open Knowledge > GitHub, choose an alias, enter `owner/repository`, and select the credential
   reference. Only an authenticated Owner can submit.
2. Refresh after the queued request completes. The source lists its exact observed commit,
   README digest, observation time, and independent scan-permission state.
3. Open Code security and explicitly enable scanning for that alias if scans are desired.
   Merely connecting or viewing the source never enables or dispatches a scan.

The connector verifies the current default branch and README. It does not claim a whole-repository
inventory, continuous synchronization, indexed citations, freshness beyond the recorded observation,
or scan completion. Searchable ingestion remains subject to the existing agent-owned document
admission and indexing workflow.

## Read the connection response

`GET /knowledge/github/sources` exposes recorded connection state and provenance, not credential
bytes. `credential_reference` names the access mode; it does not contain a private key or token.
The response keeps `knowledge_read_enabled` separate from scan permission (`enabled`), reports
`gaps` and `complete` for the bounded projection, and returns `indexed: false`.
An unavailable projection or incomplete evidence does not establish connection readiness.
Stored provenance also does not prove current private-App access or an authenticated installed
connect/readback lifecycle; retain that operational evidence separately.

## Next steps

| To learn about | Read |
|----------------|------|
| Scan permissions and evidence | [Code Security Scanning](../roadmap/operations/code-security-scanning.md) |
| Knowledge and Operator boundaries | [Console Operations](../roadmap/interfaces/console-operations.md) |
| Document admission | [Document ingestion ownership](../roadmap/interfaces/document-ingestion-agent-ownership.md) |
