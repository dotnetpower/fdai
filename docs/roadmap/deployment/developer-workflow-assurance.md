# Developer workflow assurance

The post-turn review ingress adds only a supervised Core runtime task; it adds no developer workflow authority or diagnostic shortcut.

This document defines the repository controls that keep concurrent FDAI development fast,
resumable, and fail-closed. It owns developer workflow diagnostics and latency evidence, not the
product control plane or its execution authority.

Full-stack task output keeps supervisor lifecycle/readiness and startup errors visible without
duplicating high-volume service stdout. Service-owned rotating files remain the diagnostic
source, while shared warning JSONL has a cross-process byte ceiling and explicit eviction marker.
The [local logging contract](dev-and-deploy-parity.md) owns those bounds; this changes neither
operational audit retention nor activity projections.

> Scope: issue [#116](https://github.com/dotnetpower/fdai/issues/116) tracks this bounded campaign.
> A workflow optimization never bypasses design context, focused checks, SHA-addressed CI,
> identity verification, or deployment approval. A local validation queue is an opt-in diagnostic,
> not a commit, push, or deployment authority.
>
> The local product default is the headless observation-first profile. Console full stack,
> notifications, enterprise identity, and governed execution remain explicit independent add-ons;
> developer tooling and package presence cannot select them. The no-authority `console-inbox`
> alert channel is an exception because it has no external effect: it is enabled by default and
> `FDAI_CONSOLE_INBOX=0` removes it.

## Design at a glance

You can explicitly run the Pure-Rust Lifecycle Hub (`fdai-hub`, `make lifecycle-hub-up`) and
Release Hub (`fdai-release-hub`, `make release-hub-up`) server tasks on loopback ports 8021 and
8022 (or alternate loopback ports) after preparing their private local state. Each task permits one
instance and reports readiness from its own Axum loopback URL. Neither task runs on folder open,
starts the Console stack, initializes signing keys, or changes diagnostic or execution authority.

Workspace-open hook installation uses a process task with explicit Git arguments and the workspace
working directory. It preserves Git's success or failure exit status without changing executable
permissions or printing a success message over a failed command. Only hook installation and
fast-forward-only Git auto-pull run on folder open; VPN setup and server starts remain explicit.
The design-mock task accepts both first-start and verified-reuse readiness markers from its managed
launcher, without starting the Console stack or changing developer diagnostic authority.

[GitHub connector validation](../../runbooks/knowledge-github-sources.md) separates test-only
API/identity fixtures from a separately authorized live public-repository probe. Tests prove
connection, rejection, and UI mechanics; the public probe checks the exact changed reader and
reports provider-result shapes only, without private credentials, model calls, or runtime writes.
Neither evidence level proves an installed Owner/GitHub App lifecycle, indexing, scan completion,
or deployment readiness, and neither changes developer diagnostic authority.

The test-context choice route uses the same Operator route-family assembly as other local diagnostic surfaces. Adding it changes no developer workflow socket, validation queue behavior, or local execution authority.
The Outcome Assurance read panel also uses the Operator route-family assembly, but it remains an
authenticated read-only projection. Adding it changes no developer workflow socket, validation
queue behavior, local diagnostic shortcut, or local execution authority.
Dependency updates that remediate image-scan findings remain package maintenance: they refresh manifests and locks without making local validation, queue diagnostics, or developer tooling authoritative. A fixed-version floor in both owning manifests plus the root lock regression prevents a known-vulnerable telemetry release from returning before container scanning.
Semantic result-handle storage and replay use the ordinary Operator/Core semantic request path.
They add no developer workflow socket, validation queue behavior, or local execution authority.
The governed Chaos provider workspace crate (`extensions_rs/governed-chaos-provider`) is likewise
an install artifact for the protected scenario-lab runner. Including it in the workspace `Cargo.toml`
makes its crate buildable only when the runner explicitly invokes it; it does not add a local
diagnostic socket, validation queue behavior, or developer workflow authority.


FDAI uses one read-only developer workflow diagnostic surface across local scripts. The surface
reports actionable state for shared writes, validation, context, handover, test isolation, hooks,
browser checks, local services, editor pressure, and remote preflight. Each owning mechanism keeps
its existing authority and fails closed independently.

The entry point is `python3 scripts/automation/developer-workflow.py`. It provides these bounded
commands:

| Command | Result |
|---------|--------|
| `status` | Aggregates Git, validation, handover, test-environment, hook-risk, local-service, browser-runner, and editor-pressure diagnostics. |
| `worktrees` | Reports registered worktree base drift, reclaimable merged checkouts, overlapping active paths, and shared `docs_update` hotspot collisions. |
| `resume` | Renders the latest relevant handover with current validation and worktree drift. |
| `context-plan <path>...` | Prints deduplicated current design documents and focused checks for the target paths. |
| `preflight` | Fails before a focused check when the Git index, hook state, Python path, virtual environment, or database identity is contaminated. |
| `--json` | Emits one versioned object with explicit `ok`, `warning`, or `unavailable` states. |

The command reads existing Git-common-dir state and process metadata. It does not add a second
audit log, infer session ownership after a commit, or convert an unavailable diagnostic into a
successful result.
Core bootstrap retains the existing `runtime_settings_service_from_env` test seam while production startup reuses its runtime-owned `StateStore` for one settings snapshot. This compatibility path changes no diagnostic socket, execution venue, provider identity, or deployment authority.
Core runtime entry also starts a process-owned monotonic startup observation before diagnostic initialization. It records the first post-composition guarded-ready observation through the existing self-health collector, never a profiling request, model call, provider probe, fleet rate, or developer validation authority.
`RuntimeResources` also closes the verifier and native comparison-window sources before worker/client teardown. This read-only lifetime bookkeeping neither enables diagnostics nor transfers model evidence into the developer diagnostic channel.
Core bootstrap also builds the license authority once and shares it between the execution gate and the entitlement-state publisher. The diagnostic channel neither reads nor changes that state, and a capture cannot hide the Console watermark.
Consumer startup also binds the [context-selection shadow runner](../decisioning/context-selection-policy.md#shadow-evaluation-and-evidence) to that existing store and gives pending comparisons five seconds to finish before cancelling them and closing the store. This changes neither the developer diagnostic surface nor the active prompt selection.
The Core manifest's deployed `fdai-operational-catalog-review` entry point runs outside the local diagnostic channel. Adding it changes no task-backed launcher, socket identity, capture scope, or developer validation authority. Local post-turn review mechanics tests may use loopback PostgreSQL and the in-memory event bus as evidence, but they are not deployed transport receipts or developer workflow authority.

Long-running workspace supervisors receive every required endpoint and private-file path from their
committed VS Code task. The Conversation Assurance supervisor task passes the standard loopback
Operator URL and owner-only bearer-token file path, but never the bearer value, so a source reload
and task restart preserve the authenticated local contract without relying on the editor's ambient
environment.
The committed Console frontend launch and its readiness action both use
`http://localhost:5273`. The developer-workflow regression pins the Vite host argument and browser
origin together, so a workspace edit cannot silently reintroduce the incompatible
`127.0.0.1` launch host.

`console: restart full stack` stops only a verified same-checkout managed supervisor, waits for its
lock to release, runs managed preparation, and then starts the standard Browser Entra topology.
Stopping first lets database and broker generation maintenance reject active consumers and
connections without preparing against stale processes. The task has its own terminal and readiness
matcher; stale output from a completed start task is not evidence of a new process or readiness.
Managed preparation uses local PostgreSQL and Redpanda plus an explicit Azure CLI read scope. It
never initializes or reads Terraform state, and gateway discovery grants no local executor identity.
Managed local preparation also keeps inactive consumer-group offsets within the same 24-hour
horizon as ordinary topic data and checks expiry every minute; active groups are unaffected.
The full-stack profile also prepares and starts one restricted code-security worker. Preparation
hashes every scanner image input, rebuilds a missing or stale local image, verifies its OCI label,
and generates a private worker environment. Readiness requires a fresh content-free heartbeat. The
worker service fingerprint includes its fixed-name container wrapper, which stops the exact
container on supervisor termination and refuses an already-owned name instead of creating another
consumer. Its service-runner shutdown budget is longer than the container stop deadline, so the
generic forced-stop guard cannot interrupt cleanup. The top-level stop command waits longer than
that service budget before reporting that the supervisor lock was not released.
Supervisor stop and replacement accept only the canonical launcher or its exact repo-local Copilot
wrapper while preserving PID, checkout, and lock-fd ownership checks.
Preparation also publishes a digest-bound immutable vulnerability-cache snapshot and verifies its
pointer and bytes before the worker starts. Cache invalidation follows the scanner/cache contract,
not unrelated Core source changes. Focused launcher and cache tests prove these local mechanics;
they neither activate diagnostic capture nor establish deployed scanner readiness.

![Design at a glance. The main stages are Edit and focused check, Workflow diagnostics, Focused commit, Structural pre-push, SHA-addressed CI, Remote work, Bounded handover.](../../diagrams/generated/fdai-roadmap-deployment-developer-workflow-assurance-01.en.svg)

## Measured controls

| Area | Required control | Completion measure |
|------|------------------|--------------------|
| Shared writes | Detect overlapping staged and unstaged paths, unsafe shared-index commands, and active path reservations. | No unresolved overlap or unsafe commit command at the commit boundary. |
| Validation | Report focused-check state, pushed-SHA CI state, and optional queue diagnostics without making local receipts authoritative. Route documentation, operator, evaluation, dependency, frozen-scenario, and Terraform changes to their owning expensive jobs; split the full Python regression suite across four balanced shards. The required contracts job repeats the documentation-site source checks that Pages runs only after merge. | Ordinary commits and pushes never wait for the optional queue; required CI remains attributable to the exact pushed SHA, and unrelated expensive jobs finish as intentional skips. A pull request that breaks diagram migration, the Neural View source graph, or site tests fails before merge. |
| Design context | Resolve a deduplicated route plan without treating cached bytes as proof that a new session read the design. | One plan per task and no repeated read of an unchanged required document in the same session. |
| Session continuity | Persist bounded, secret-free worktree, diff, validation, and next-check metadata. | A new session resumes from one handover command without repository-wide discovery. |
| Focused tests | Detect Python import, database, runtime environment, and checkout contamination before a test starts. | A contaminated check fails before importing task code or opening a database connection. |
| Hooks | Detect staged and unstaged overlap and preserve deterministic recovery guidance before a mutating hook runs. | Hook failure does not silently discard task-owned work. |
| Browser checks | Prefer focused CLI Playwright checks and preserve the shared 10-slot lease contract. | Browser-tool use is limited to one bounded final interaction when CLI evidence is sufficient. |
| Local services | Probe every standard local service independently with bounded timeout and ownership diagnostics. Require fresh per-partition progress from the primary Core change consumer and aggregate its latest lag. | Full-stack readiness names every unavailable service, rejects missing or stale lag evidence and aggregate lag above 1,000 records, and never infers readiness from the SPA. |
| Development diagnostics | Profile each Core or Operator process started by the standard task-backed local launcher through an owner-only Unix socket and bind the result to its exact source inputs. | A bounded packet separates latency, CPU, Python heap, and untracked memory, then GitHub Copilot diagnoses only an exact matching workspace snapshot. |
| Editor pressure | Separate host pressure, extension pressure, and upstream browser payload cost. | Diagnostics identify the owning process or classify the limitation as upstream. |
| Remote preflight | Retry only transient read failures within a fixed attempt and time budget. | Permanent authorization and policy failures fail immediately; retries never mutate Azure. |

Every diagnostic is bounded. Git history scans inspect at most 64 commits, validation latency uses
at most 50 receipts, changed-file output uses at most 20 paths, process output uses at most 20 rows,
HTTP probes use the committed local port inventory, and Azure reads use at most three attempts.

The CI scope resolver is deterministic and fail-safe. A change to the CI workflow selects every
scoped surface, and an unclassified path falls back to every scoped surface instead of skipping
unknown consumers. Python changes retain full regression, safety-core coverage, database,
governance, and derived-source checks. Operator and evaluation checks follow their own source and
shared dependency inputs. Markdown under the instruction, skill, prompt, and agent directories is
documentation; executable skill assets remain conservatively classified. The required join accepts
only successful jobs and intentional skips, so scope routing reduces unrelated work without
converting a failed or cancelled check into success.

## Development diagnostic channel

The standard task-backed local launcher always enables the development diagnostic channel for Core
and Operator processes. Each process exposes one owner-only Unix socket only when the execution
venue is `local`; direct process starts outside that launcher require the complete source and digest
binding before diagnostics can be enabled. No HTTP, browser, Teams, Slack, Event Bus, or
managed-resource route reaches this socket.
The same launcher opts the local semantic runtime into skew-bounded pending-state reads when its
inventory or state-store DSN already exists. This setting binds a read-only product capability, not
the diagnostic socket; it grants no provider identity, validation authority, or deployment
activation, and every unsupported or unavailable read remains partial.
The launcher also turns on result handles for follow-up questions and generates an owner-only local
key file for them. This grants no authority and the setting stays off outside local development.
The observer-proposal consumer is a normal application lifecycle worker, not a diagnostic channel.
Its readiness joins the Operator worker checks; its GET projection neither reaches this socket nor authorizes a stack restart or live provider probe.

Operator composition also reads the default-off semantic authentication receipt-reference setting and, when it
is on, wraps the semantic outbox with per-request receipt retention. It changes no diagnostic socket, launcher,
capture scope, or developer validation authority.

The `status` and `capture` commands find each service's identity-bound socket by sending a bounded
protocol request to the newest candidates and keeping the one whose live server names that service.
A socket path left behind by an interrupted process is unavailable, not healthy.

The process-local probe retains bounded latency aggregates and reads content-free process state.
An explicit capture can run `cProfile` and `tracemalloc` for at most 30 seconds, one capture per
process. The packet reports repository-relative function or file locations, CPU time, Python heap
differences, resident memory, garbage collection, thread and file-descriptor counts, event-loop
delay, capture overhead, truncation, and unavailable reasons. Event-loop delay is only the
overshoot of the requested asynchronous sleep; CPU/heap snapshot processing remains visible in
total measured duration and cannot inflate the lag field. It does not persist heap objects,
request or answer bodies, environment values, provider payloads, credentials, or hidden reasoning.
The Operator semantic runtime may validate assurance answer-generation attribution, evaluator-model
attribution, and a held assessment state for the product projection. Those fields remain product
conversation data and never enter the diagnostic probe, packet, export, or Copilot review.
The runtime delegates content-redacted query activity projection and verified document-answer
materialization to focused modules. Event ordering, replay cursors, progress monotonicity, deadline
holds, diagnostic timing, and no-execution authority remain owned by the durable runtime. A deadline
hold that the runtime builds itself persists through a separate local-hold path, because only a Core
projection carries the evidence digest and projection identity that ingest recomputes.

### Semantic decision traces

A timing profile shows where a turn spent time, not why the runtime understood a question the way
it did. When the channel is enabled, Core keeps one content-free decision trace for each completed
semantic turn in a process-local buffer. A trace records these steps in order:

1. The routing preflight or adaptive plan.
2. Each recorded judgment attempt.
3. The closed-choice grounding calls.
4. The planner's own decision events.
5. The executed intent graph.
6. The outcome.

The planner already emits structured decision events for judgment retries, rejected proposals,
unresolved target spans, T2 escalation, recovery, grounding, and the selected plan source. The
semantic turn consumer binds one bounded collector to each turn, and a logging handler that exists
only in the enabled channel copies those events into it. Each event keeps only allowlisted fields.
A rejected judgment event names the closed constraint roles, such as `times` or `restricts`, that
the independent constraint reading found uncovered. The outcome step also keeps the planner's own
disposition and reason code, because the public projection can reduce several planner reasons to
one generic hold.

A trace keeps only typed machine values:

- Model-authored tokens, such as the operational family, request topics, context dependency, target
  kinds, intents, facets, and output shapes, are kept only when they belong to the reviewed
  vocabulary. That vocabulary contains the words in the customer-agnostic prompt and vocabulary
  catalogs. Any other model-authored token becomes the constant `~` marker, and the step counts
  and flags it for review.
- Server-constructed tokens, such as reason codes, dispositions, plan sources, capabilities,
  ObjectType, LinkType, and FunctionType names, and evidence posture, must pass the closed-token
  grammar. That grammar rejects hyphens, spaces, quotes, and non-ASCII text.
- Counts, flags, and target kinds in order. Source offsets are compared inside the process to
  derive the uncovered-target cue and never leave it.
- Predicate property and operator pairs. A predicate value is kept only for a `type` predicate
  whose value is a reviewed resource type identifier.
- Process-local aliases in place of model deployment names and session identifiers. An alias
  neither reveals its value nor links traces across processes.

A trace never keeps question or answer text, target or canonical values, quotes, other predicate
values, clarification or draft text, evidence rows, resource identifiers, request or response
bodies, or hidden reasoning. The packet schema checks the token grammar again and validates that
every cue points at an existing step. Recording is bounded best effort. It waits at most ten
milliseconds for the buffer lock, catches its own failures, and never raises into or blocks the
product turn. The buffer keeps at most 50 traces of at most 16,000 bytes each. It starts empty after
a restart and leaves the process only in an explicit owner-only capture or export. Each packet
reports cumulative evicted and rejected counts. A rejection among the last 50 recording attempts
adds the `decision_traces_rejected` limitation, and reading a snapshot changes no state. A packet
without decision data keeps the schema `1.0.0` wire shape, and a packet with decision data uses
schema `1.1.0`. The collector records a trace when the semantic turn ends, from the last projection
the turn built, so a later hold, such as a wire-budget or result-store hold, replaces an earlier
answered projection.

Each cue names a code and the step to inspect. Cues cover:

- An adaptive routing takeover or an active-thread dependency.
- A judgment retry, rejection, ambiguity, or unreviewed model token.
- A preflight target that no judgment target covers, or a type target without a bound type
  predicate.
- A model frame or plan call, unresolved frame terms, or a rejected plan.
- T2 escalation or withholding.
- A clarification, held, unsupported, advisory, or partial outcome, no ontology read, or incomplete
  evidence.
- A compiled-answer outcome, or a word-recovered plan held by the released typed reading.

A compiled-answer event also names the one selection rule a declined compilation failed, its batch
count, and the shape of the last form pass. The shape lists each mention and goal only by its
form-local id and closed values, such as `m1:instance:name`, `qualifier:m2:m1:containment`, or
`measure:g1:count:container`, so a reviewer can see that a kind was stated as a qualifier without
reading the question. An invalid review names why the extraction could not serve, such as a quote
that is not in the question, without the quote. A server reason that ends in a span, such as an
uncovered constraint with its offsets, keeps its closed code prefix and drops the span, and the event
lists the goals whose relation roles two blind readers swapped. The local prompt-source check writes
its diagnostics to standard error, so `dev-discuss explain` can still read the service input digest
while an explicit uncommitted-prompt opt-in is active.

When the form path reads a question a second time, the replaced sample's decline appears as its own
`semantic_form_sample_declined` event with the same closed fields. A turn that recovered on the second
sample therefore still shows why the first one failed. The local plain service log renders the same
form-path decision fields for the compiled-answer logger only, and only as closed tokens, so a held
turn stays explainable from the log file after a restart clears the trace buffer.
Each compiled-answer event also lists which passes were repaired and the closed codes of the
faults that caused each repair, because a repair costs one more form call. Each ObjectSet read logs
`ontology_object_set_stages_timed` with its materialization, refresh, and receipt milliseconds and
its object count, so a slow read points at its stage without a profiler.

A cue is a review pointer, not a causal conclusion. `dev-discuss explain` captures a snapshot and
prints each trace with its cues. The reviewer compares them with the questions they asked, because
those questions never enter the packet. Frame and plan provenance appears as model call counts
and the planner's reported plan source.

| Critique | Revision |
|----------|----------|
| The token grammar alone is not a privacy boundary, because model-authored open tokens can echo a resource name. | Model-authored tokens require reviewed vocabulary membership; value-bearing fields are never read. |
| Re-parsing model responses cannot show every decision, because some responses are blank, truncated, or never observed. | The planner's own structured decision events are captured per turn, and unparsed calls are marked instead of guessed. |
| Truncated digests of deployment names and sessions can be guessed or linked. | Process-local aliases replace both values. |
| Exact target offsets disclose question structure. | Offsets stay in the process; traces keep target kinds and the derived uncovered-target cue. |
| A recording defect or lock wait could affect the product turn. | Recording catches its own failures, waits at most ten milliseconds, and assigns sequence and position under one lock. |
| Retained history could be mistaken for capture-window evidence, and one rejection could mark every later packet incomplete. | Packets carry cumulative evicted and rejected counts; only a rejection among the last 50 attempts adds a limitation, and each trace keeps its recording time. |
| A new packet field could break schema `1.0.0` readers. | Packets without decision data keep the `1.0.0` wire shape and digest. |
| A bare cue cannot show which step to inspect. | Each cue carries a validated step index. |
| Implementation review: socket discovery's snapshot consumed the rejection watermark, so the saved packet looked complete. | Snapshots are side-effect free, and a snapshot capture reuses the discovery packet. |
| Implementation review: the first projection was recorded even when the turn delivered a later hold. | The collector records at turn end from the last projection built. |

Every packet binds the Git revision, local service input digest, worktree patch digest, process
identity, runtime-scope receipt digest, time window, and packet digest. Capture admission compares
the canonical service input digest. Git revision and worktree digest remain provenance, so a commit
or edit outside that service's inputs does not invalidate a running service. A GitHub Copilot review
uses an owner-only export and import boundary and retains the full workspace identity. Review is
rejected when the workspace identity or packet digest changes.
The launcher keeps the socket under the checkout-private `.fdai` directory and derives its short
name from the service and complete runtime identity. This keeps the Unix socket within the
100-byte portable path limit in long worktrees without weakening process separation.
Copilot may inspect the matching workspace and propose a diagnosis, but the runtime
does not call Copilot, read repository files, edit code, open a pull request, or grant merge or
execution authority. System Knowledge can explain the release contract, while live measurements
remain owned by this development workflow.

Profiled full-stack startup completes prerequisite preparation before either diagnostic socket
exists. The managed full-stack task defers authoritative inventory refresh to its continuous
inventory reconciliation process so the Console, Core, and Operator processes can start in
parallel with that refresh. Complete readiness still waits for active-scope inventory coverage and
the analyzer's clean first tick; standalone preparation retains the synchronous inventory stage.
Preparation emits content-free stage durations for pre-process bottlenecks, while the sockets
measure only the running Core and Operator processes. The local Core launcher uses its service-owned
entry point. The Operator ASGI factory binds its runtime-scope receipt even when
Uvicorn loads the factory directly, then appends launcher-enabled diagnostics to the composed
application lifecycle without expanding the production composition root. Running `dev discuss: start or restart profiled services`
replaces a stale instance of the same always-profiled local stack. It terminates only a verified
supervisor from the same checkout and waits for the supervisor lock to be released before starting
new children. GitHub Copilot in the active coding session reviews exported
packets; no FDAI runtime or Azure OpenAI deployment is selected or invoked by the diagnostic
channel. A profiled service reuse fingerprint includes its canonical service input digest, including
the runtime-diagnostics package. A relevant input change replaces the stale process without
restarting it for an unrelated commit or worktree edit.
Local readiness recognizes the service-owned Core executable as the process owner and
accepts fresh semantic-consumer progress followed by a fresh heartbeat. It also requires
timestamped primary change-consumer progress for every observed partition, sums the newest lag, and
rejects missing evidence or a total above 1,000 records. A measurement with backlog must be no older
than 75 seconds, because the event bus reports it every minute. The event bus re-reports a caught-up
partition whose offsets stopped moving only every five minutes, so a zero-lag measurement stays
current for 375 seconds and an idle stack no longer looks stalled. When an inventory
generation changes before its ontology checkpoint is projected, the local analyzer remains
unready but retries target resolution within five seconds instead of waiting its full loop interval.
The profiled Core runtime also owns one bounded asynchronous pool for its shared StateStore and
closes that pool after dependent workers and transports stop. Development diagnostics can measure
the resulting process and connection counts but never turn those measurements into authority.
The startup settings snapshot reuses that runtime-owned pool instead of creating a temporary pool
whose workers outlive their event loop. Pantheon subscriber shutdown uses a second bounded
finalization phase when broker cleanup reaches the first drain deadline; completed tasks are
gathered before their references are removed.
The local analyzer closes its tick-scoped decision-evidence and run-receipt StateStore pools before
the next loop interval. A clean tick cannot leave asynchronous pool workers for garbage collection,
and a persistence failure still closes its store before readiness remains unavailable.
The inventory connector snapshot store and observation campaign stores follow the same explicit
close contract, including failed runs, so managed local loops do not accumulate stale pool workers.
The analyzer's local broker connection also performs a bounded read-only lookup of an uncertain
analyzer publication after restart. A missing match never authorizes republication or readiness.
The analyzer dependency-composition module owns the lookup construction; the CLI passes only the
validated broker endpoint, execution venue, and workload identity.
The managed launcher explicitly forwards the service-owned StateStore DSN to that analyzer process,
so the decision-evidence admission provider is bound before target selection. The binding is
read-only and cannot promote an ActionType, raise autonomy, or grant execution authority.
When database recreation requires a destructive local broker generation reset, preparation holds
the stack lock and every managed service lock through group and topic deletion. A disconnected but
still-running consumer therefore cannot appear idle and reconnect to a deleted topic.

## Validation stages and reuse

Development checks target changed behavior, not the act of creating a commit. A changed-test
whole-suite fallback prints the selected scope and stops before execution unless an explicitly
requested local whole-suite run supplies `--allow-full-suite`. The focused
`verify.sh --full <path>` facade runs only the selected pytest target. Additional owning static
checks are explicit; route plans never add an unscoped repository runner to every path.
Workflow guidance keeps the Constitution and traceability context; deeper runtime authority
documents load for changes to those runtime contracts rather than every CI tooling edit.
The pre-commit derived-source gate always enters a lightweight staged-input selector. It runs the
complete check only when a pinned document, a System Knowledge source, the catalog, its checker, or
the hook configuration changes. The selector derives the source set from the staged catalog, so a
new registered source does not require a manually synchronized hook path filter.
A developer can check a working tree for security issues before committing with
`scripts/operations/code-security-scan.sh FOLDER --include-uncommitted` uses the package's
`fdai-code-security` entrypoint inside the scanner image. That scan is local
feedback only: its snapshot revision has no commit, so it can't certify a commit or serve as the
base of a remediation pack. Local and deployed Operator data-source registries declare the same
code-security review, repository, and scan-request projections.
Core quantity/accounting checks use the root development extra's locked Kubernetes utility without contacting a cluster. Its untyped import exception is limited to `kubernetes.utils.quantity`; the adapter validates returned Decimal values. Model-aware conversation token accounting follows the same dependency rule: the root development extra and both owning service manifests declare `tiktoken`, and the shared `Cargo.lock` fixes one version for Core and Operator validation. Dependency changes retain focused ownership and Core-wheel checks and do not enable the diagnostic channel or live collection.
When root CI collects service sources, its `dev` extra mirrors every third-party package imported by
those sources. Service manifests remain authoritative for runtime images and package ownership.
Root CI also collects the standalone `lifecycle/` distributions: the root pytest, ruff, and mypy
settings and the changed-path test scope include them. The Hub keeps its own lock, like
`packages/deployment-cli`, and runs its command with `uv run` from its own directory. The lifecycle
agent has no lock of its own: it runs in the root development environment, which already provides
its dependencies.

| Stage | Required evidence | Reuse boundary |
|-------|-------------------|----------------|
| Edit | Owning focused tests and affected static contracts | Reuse only while code, tests, checker, configuration, dependencies, tools, and relevant environment inputs remain equal. |
| Commit and push | Delivered content matches the tested inputs; hooks retain their owning controls | A new commit identifier alone does not invalidate a content-bound local result. Dirty content cannot certify a clean commit. |
| Merge | Required CI on the actual integration revision | Local results do not replace required remote checks. A merge request does not also request a local whole-suite run. |
| Release candidate | Selected images are built, scanned, published, and attested by the protected workflow. Typed shared packages include their marker and wheel in every declared consumer image. | Reuse a verified candidate digest instead of building every source commit or every environment. |
| Deploy | Exact source, digest, provenance, approval, policy, and fresh evidence | Local caches grant no deployment authority; stale vulnerability evidence can require a new scan of the same digest. |

A dependency lock change is validated in an environment synced from that lock, such as a task
worktree's own virtual environment, because the shared development environment still holds the
previous versions. For a transitive security update, that validation runs the focused tests of the
repository code that uses the package or the packages that depend on it directly, such as Alembic for Mako and aiohttp for multidict.

The local structural runner can reuse successful results across the optional validator and push
hook only when its complete content and execution context match. Gates without a proven narrower
dependency set use the complete tracked tree. Missing, malformed, failed, or mismatched cache
records cause execution, never a successful fallback. Cache availability is optional.
Structural receipts expire after 24 hours and retain at most 128 entries in Git-common-dir
`fdai-local-validation` state. Up to `FDAI_LOCAL_VALIDATION_SLOTS` (default 4, maximum 16) pooled
scratch slots reuse verified dependency environments and share the content-addressed `receipts/`
directory before an all-slots-busy push falls back to an uncached private checkout. Related hook
commands share one environment preparation per group. When a roadmap owner delegates its status
section to `docs/roadmap-implementation/<area>/<name>.md`, updating that ledger satisfies the
route's design-impact check without requiring an artificial edit to the paired normative design
document. When `rustc` is available, `scripts/automation/sdlc_rust_accelerator.py` compiles the
zero-dependency `tools/fdai-sdlc-rs` crate once into a digest-pinned owner-only binary under
`fdai-local-validation/bin` to parallelize `tracked_snapshot`, `installed_digest`,
`worktree_digests`, and `check-translations.sh`, falling back transparently to the Python and shell
implementations when `rustc` is absent or `FDAI_DISABLE_RUST_ACCELERATOR=1` is set. Read-only
`developer-workflow.py worktrees` probes use `--no-optional-locks` and NUL-delimited `-z` output,
filter internal validation scratch worktrees before applying the `MAX_WORKTREES` bound, exclude
locked checkouts from `reclaimable_worktrees`, expand graduated service route aliases, and split
rename/copy porcelain paths so diagnostics never contend on worktree `index.lock` files. Explicit
`developer_workflow_worktrees.py prune` previews or removes only clean, unlocked, already-merged
non-primary checkouts, while `developer_workflow_worktrees.py sync` validates ref syntax before Git
calls, detects squash-merged tree-identical bases without creating an empty merge commit, and
reconciles only in-scope pre-merge `translation_source_sha` front-matter conflicts whose merged
Markdown heading levels match, append-only implementation-ledger table data rows for delegated
owners, and additive `service-suites.json` registrations, aborting fail-closed on any failed
merge/commit or other conflict.
Fast-gate cache identities are computed once before and after the batch, not once per gate.
Pure checks bind content; history checks also bind revisions and refs. Input drift rejects the
batch. Integrity and external-evidence checks remain uncached; CI runs retain their own environment.
The changed-test runner behind `tests-for-diff.sh --run` follows the same rule. A shard pass is
reused only under one content identity: the bytes of every tracked and untracked, non-ignored
working-tree file, which include the selected tests, their sources, and the lock file; the
structural runner's installed-environment digest of the project environment that `uv run`
selects, without the bytecode caches that tests write; the exact pytest command; and the
interpreter, pytest, uv, and locale variables. A pass recorded under any other identity, including
a legacy command-only marker, runs again. A run records a pass only when the working tree,
including the status times of its files, and the environment are unchanged after every shard
finishes. A working-tree change reverted during the run, or an environment that `uv run`
synchronized during it, therefore records nothing until the next run. An identity that can't be
computed disables reuse.

Documentation updates refresh only the translated files actually reviewed. Coverage candidate
selection can use existing reports as hints; a one-module task measures that module, not a mandatory
whole-tree baseline. Visual validation expands from changed slides or routes to shared-layout
consumers and complete release deliverables, rather than repeating every viewport for each edit.

The tradeoff is later discovery of unrelated integration or packaging failures. Required CI,
targeted build-input checks, conservative unknown-path fallback, and protected candidate validation
retain those checks at the owning boundary. Measure queue, setup, check execution, and repeated
work separately; this design does not claim a latency reduction without comparable run evidence.

## Local database growth controls

The runtime database on loopback port 5432 is governed by lifecycle retention (generation counts,
reachability, completion status, and verified archive anchors) rather than a byte-size ceiling:
preparation never refuses startup or forces recreation because of database byte size. The launcher
sets a 30-minute change-driven inventory scan floor and a 5-minute analyzer tick, the Postgres
container compresses WAL with zstd, and `compact-local-database.py` and
`archive-audit-segments.py --prune` bound disposable state and rotate cold audit rows out as
verified, anchor-pinned zstd segments. Explicit `--recreate` first archives and verifies every
audit row and is refused if that fails. The
[storage runbook](../../runbooks/database-storage-efficiency.md) owns the commands and limits.

## Safety boundaries

- The diagnostic surface is read-only. It does not stage, restore, reset, commit, kill, restart,
  deploy, approve, or promote.
- Design-context reuse is session-scoped and content-addressed. A handover can name required
  documents, but a receiving session still reads current content before a high-risk edit.
- Optional queue evidence remains commit-addressed. Queue latency warnings never mint receipts,
  authorize a push, or skip failed stages.
- Environment checks compare normalized identities without printing credentials, tokens,
  connection strings, tenant values, or customer resource names.
- Azure retry applies only to safe reads and transient transport or throttling responses. The
  approved-host check runs before every attempt, and exhausted retries return one `PreflightError`.
- Upstream VS Code and Copilot behavior is not reimplemented in the repository. Repository controls
  provide bounded diagnostics and lower-cost validation paths.
- Enforcement remains with the existing edit hook, commit-scope hook, focused test runner,
  structural pre-push gates, SHA-addressed CI, and deployment preflight. The optional validation
  queue and unified command report state and never become alternate authority paths.

## Failure behavior

| Failure | Diagnostic behavior | Owning enforcement |
|---------|---------------------|--------------------|
| Git-common-dir state is missing or malformed | Report `unavailable` with a stable reason code. | Existing Git and hook commands fail independently. |
| An optional validation receipt has invalid timestamps | Exclude it from latency calculation and report the invalid record count. | Optional receipt verification remains unchanged. |
| A handover references unreachable history | Report drift and the nearest relevant reachable handover when available. | No branch or worktree is changed. |
| A registered roadmap campaign worktree was deleted | Remove only that configured campaign's stale Git registration, recreate its isolated branch checkout, restore local dependency links, and run the cycle there. | The timer starts from the primary project checkout, so a missing campaign directory cannot prevent recovery or prune another worktree. |
| A local service probe times out | Report the service and port as unavailable. | The service task remains independently controlled. |
| VS Code process data is unavailable | Classify editor pressure as upstream-unavailable. | Focused CLI validation remains available. |
| Azure returns a permanent error | Stop after the first attempt. | The read-only preflight fails closed. |

## Critique protocol

Each round starts with one falsifiable finding and ends with a focused check. A rejected finding is
recorded when the existing control already lowers residual risk to Low. Production changes are
limited to independently verified findings, and the final review repeats the full threat list.

The campaign uses these severity definitions:

| Severity | Meaning |
|----------|---------|
| Critical | Can lose or misattribute work, bypass a required gate, or produce false validation. |
| High | Repeatedly blocks autonomous progress or can validate the wrong checkout or environment. |
| Medium | Causes material delay or manual recovery without weakening a safety decision. |
| Low | Bounded inconvenience with deterministic diagnosis and recovery. |

The implementation sequence keeps one finding per round:

| Round | Focus | Planned evidence |
|------:|-------|------------------|
| 1 | Unified status schema and bounded collection | Focused workflow CLI tests |
| 2 | Shared-index and staged/unstaged overlap diagnosis | Synthetic dirty-index tests |
| 3 | Validation pending age and latency calculation | Synthetic queue state tests |
| 4 | Deduplicated design-context plan | Existing route fixtures plus CLI tests |
| 5 | Resumable handover schema and drift detection | Handover compatibility tests |
| 6 | Python, checkout, and database contamination preflight | Poisoned environment tests |
| 7 | Hook recovery diagnosis | Staged/unstaged overlap fixtures |
| 8 | Browser runner and local-service readiness summary | Static lease and bounded HTTP probe tests |
| 9 | Editor pressure classification | Stubbed process and pressure records |
| 10 | Azure transient retry budget | Stubbed HTTP and timeout tests |
| 11 | Existing-control adversarial review | Design-context, route, and port-pool focused suites |
| 12 | Integrated residual-risk review | All campaign-focused checks and exact diff selection |

## Assurance results

The campaign completed 13 independent rounds. Each accepted finding landed in a focused commit,
and rejected findings cite an existing control or direct test.

| Round | Result | Focused evidence |
|------:|--------|------------------|
| 1 | accepted | Versioned read-only status schema; 2 workflow tests passed. |
| 2 | accepted | Shared index overlap diagnosis; 3 workflow tests passed. |
| 3 | accepted, then hardened again in round 13 | Pending age and receipt latency; 4 workflow tests passed. |
| 4 | accepted | Deduplicated route documents and checks; 93 design-context and workflow tests passed. |
| 5 | accepted, then hardened again in round 13 | Handover schema v2 and drift; 8 handover and workflow tests passed. |
| 6 | accepted | Secret-free environment contamination preflight; 7 workflow tests passed. |
| 7 | accepted | Hook recovery classification; 8 workflow tests passed. |
| 8 | accepted, then hardened again in round 13 | Browser leases and six-service readiness; 10 workflow tests passed. |
| 9 | accepted | Host and client pressure separation; 11 tests passed in 1.01 seconds after removing unnecessary client probes. |
| 10 | accepted | Azure transient-only bounded retry; 6 preflight tests passed without Azure access. |
| 11 | accepted | Existing controls: 163 Python tests and 6 Playwright port-pool tests passed. |
| 12 | accepted | Collectors split to 248, 276, and 195 lines; 11 workflow tests passed. |
| 13 | accepted | Window uncertainty, invalid receipts, malformed handover, and wrong-checkout core readiness fail closed; 48 tests passed. |

The final independent re-review found no residual above Low. It accepted these bounded Low risks:

- Only 20 overlap paths render, while `overlap_count` retains the exact total.
- Linux PSI thresholds are conservative fixed diagnostics, not authority or autoscaling decisions.
- A target symlink that resolves outside the repository is rejected with
  `context_target_outside_repository`.

The review also rejected one false finding that Azure retry was absent. The transport implementation
and focused throttle, permanent-error, and retry-exhaustion tests prove that behavior.

## Residual Top 20 campaign

Issue [#118](https://github.com/dotnetpower/fdai/issues/118) extends assurance to the next ten
measured bottlenecks. The original Top 10 controls remain unchanged.

| Rank | Residual bottleneck | Measured baseline | Hardening round |
|-----:|---------------------|-------------------|-----------------|
| 11 | Validation records from inactive lanes | 822 pending records: 1 active checkout ancestor, 394 retained-ref commits, and 427 unreferenced commits | Conservatively retire only old records unreachable from every checkout and retained ref. |
| 12 | Historical validation latency mixed with current throughput | Latest 50 receipts reported p95 779.346 seconds without cohort age | Separate current-cohort latency from historical debt. |
| 13 | Automation test selection uncertainty | Automation changes already select `tests/integration/scripts`; prior broad selection came from a Makefile change | Verify and retain the existing focused ownership rule. |
| 14 | Probe instrumentation in warning candidates | 905 of 1,901 warning rows used explicit `PROBE_` messages | Exclude explicit probes from actionable warning counts while retaining raw logs. |
| 15 | Core runtime readiness attribution | The standard stack reported five of six ready while a runtime process existed in another checkout or wrapper | Bind readiness to the exact checkout and runtime command. |
| 16 | Destructive Git commands from agent tools | Commit pathspecs were guarded, but reset, restore, clean, checkout, and stash were not | Require an explicit approval marker for destructive commands. |
| 17 | Dirty-tree validation recovery | A validation subagent restored uncommitted documentation despite a no-edit instruction | Surface and block unsafe dirty-tree validation entry points. |
| 18 | Issue lifecycle type drift | A completed task regained `needs-triage` because it lacked a canonical type label | Require a type label before project start. |
| 19 | Sequential local readiness probes | Five HTTP probes each had an independent 0.5-second timeout | Run probes concurrently under one bounded budget. |
| 20 | Repeated Git discovery subprocesses | One status invocation resolved the same repository and common directory for multiple sections | Reuse one invocation-scoped repository context. |

Each round uses a focused falsifying check. A finding already covered by the current implementation
is rejected with evidence instead of adding duplicate code. The exit condition is another
independent review with no residual above Low.

### Top 20 assurance results

The extension completed 22 rounds, numbered 11 through 32 because independent review opened 12
additional hardening and evidence rounds.

| Round | Result | Evidence |
|------:|--------|----------|
| 11 | accepted | Old unreferenced pending records are previewed by age and reachability before maintenance. |
| 12 | accepted | Current 24-hour receipt latency and historical debt are reported separately. |
| 13 | rejected | Existing `test_script_change_selects_moved_integration_script_tests` already proves automation changes select `tests/integration/scripts`; broad selection remains correct for Makefile and other global inputs. |
| 14 | accepted | Explicit `PROBE_` and `diagnostic_probe` records remain in raw logs but are excluded from bounded actionable warning counts. |
| 15 | accepted | Core runtime readiness reports exact checkout ownership and other-checkout owner counts without treating them as primary readiness. |
| 16 | accepted, hardened in rounds 21 and 23 | Destructive Git requires an explicit approval marker. |
| 17 | accepted | `delegation-preflight` rejects dirty snapshots, and the always-on agent contract forbids delegated validation of a dirty worktree. |
| 18 | accepted | Project start requires exactly one canonical work type before assignment or board mutation. |
| 19 | accepted | Five HTTP probes run concurrently under their fixed 0.5-second per-probe timeout while output order stays stable. |
| 20 | accepted | One status invocation resolves repository and Git common-dir context once. |
| 21 | accepted | Absolute-path, `env`, `command`, and `git -C` destructive commands are guarded. |
| 22 | accepted | Reachability uses one batched all-ref plus checkout-head traversal, apply recomputes the set, and retirement moves records to quarantine instead of deleting them. |
| 23 | accepted | Recursive shell parsing covers `sh -c`, `bash -lc`, `zsh -c`, and wrapped bare commits. |
| 24 | accepted | A quarantined record automatically returns to pending when a checkout or ref reactivates its commit. |
| 25 | accepted | Validator `reset --hard` and `clean -ffdx` fail closed unless their target is the exact Git-common-dir scratch worktree. |
| 26 | accepted | An explicit selector contract proves `developer-workflow.py` changes select only `tests/integration/scripts`. |
| 27 | accepted | The real pre-tool dispatcher routes direct, absolute, `git -C`, `env`, and shell-wrapped mutations and commits into the deny policy. |
| 28 | accepted | Validator scratch preparation rejects a symbolic-link path before reset or clean, and a sentinel test proves the target remains unchanged. |
| 29 | accepted | Empty commit pathspecs, forged comment approvals, Git aliases, and symbolic-link state roots fail closed through the real hook and validator paths. |
| 30 | accepted | Config-env aliases and mid-word hash tokens cannot bypass destructive-operation or commit-scope policy. |
| 31 | accepted | Unresolved config-env alias definitions fail closed even when their values came from an earlier shell export. |
| 32 | accepted | Every repeated config-env option is scanned; separate and equals forms are pinned for destructive and commit aliases. |

Focused integration passed 231 tests before the review-driven rounds. The final focused suites
passed 40 integrated dispatcher and parser fixtures, 3 scratch ownership guards, 37
validation-queue tests, and 85 validator plus selector tests. Ruff and strict mypy passed on the
changed workflow source. The final independent review found no residual above Low.

The remaining Low risks are explicit and bounded:

- The warning summary scans at most 5 MiB and 5,000 rows, so an older actionable warning may remain
  outside the current diagnostic window while the raw log stays unchanged.
- Retired pending records remain under Git-common-dir quarantine until a later maintenance policy
  removes them; automatic reactivation prevents validation starvation.
- The terminal guard covers declarative shell command strings issued through agent tools. It does
  not attempt to prove the behavior of arbitrary generated programs, which remain governed by the
  user-request, code-review, and clean-snapshot contracts.
## Bounded wait campaign

Issue [#122](https://github.com/dotnetpower/fdai/issues/122) bounds the long timeouts, fixed
sleeps, and serial polling that dominate turnaround. Over seven days 68 of 143 sessions exceeded
one hour and 36 sessions carried 51 explicit wait complaints.

The governing rule is that a total timeout is not stall protection. A large envelope makes a
stalled run indistinguishable from a slow one, so every long operation declares a per-stage
deadline, a no-progress deadline, a progress signal, and a resumable checkpoint.

| Rank | Bounded wait | Measured baseline | Remedy |
|-----:|--------------|-------------------|--------|
| 1 | Assurance request pacing | 99 fixed 15-second sleeps added 24 minutes 45 seconds to a healthy full cohort | Target a minimum spacing between request starts and absorb the turn duration. |
| 2 | Transport retry delay | One fixed 60-second sleep per retryable failure | Derive a bounded exponential delay clamped to a declared maximum. |
| 3 | Assurance stall detection | One 4-hour envelope with no per-turn or per-question deadline | Fail a stalled turn in 3 minutes and a stalled question in 5 minutes. |
| 4 | Assurance resume | An external termination discarded every completed question | Persist a checkpoint bound to source, workspace, target stack, and evidence identity, and resume the outstanding questions. |
| 5 | Assurance progress evidence | A long run emitted no completion signal until the end | Emit one bounded progress line per completed question. |
| 6 | Repeated live verification | Each small fix repeated a restart, canary, and full gate | Require batched verification and release-boundary cohort runs in the agent contract. |
| 7 | Roadmap agent envelope | One 4-hour budget also bounded a one-second translation check | Give the agent, changed tests, and quality checks separate budgets. |
| 8 | Roadmap service envelope | `TimeoutStartSec=5h` and `2h` exceeded the real stage sum | Bound each unit just above its declared stage budgets. |
| 9 | Deployment migration polling | Each job carried its own 30-attempt product | Declare one cumulative 900-second migration deadline. |
| 10 | Deployment revision polling | Each app carried its own 24-attempt product | Declare one cumulative 300-second revision deadline. |
| 11 | Azure preflight budget | 32 pages times three attempts multiplied the per-attempt timeout | Add one overall preflight deadline that also caps each request. |
| 12 | Browser server startup | Each Playwright server waited 120 seconds | Halve the wait so a misconfigured server surfaces sooner. |
| 13 | Dependency download | `--retry 5` with a 300-second retry window per job | Reduce to `--retry 3` with a 120-second retry window and a 90-second transfer cap. |
| 14 | Remote drift detection | Auto-pull observed remote drift after at most 600 seconds | Poll every 180 seconds while preserving the clean-tree and validation guards. |
| 15 | Excluded fast tests | `tests/live-e2e/**` excluded every Vitest file in that directory from every ordinary run | Exclude only Playwright specs so the fast contracts run in the normal loop. |
| 16 | Replayed assurance authority | A cohort completed from a checkpoint could publish without answering any question against the live stack | Re-verify at least one question live and require every retained answer to describe one governed generation. |
| 17 | Unfalsifiable live proof | The released question could be one that never carries a generation digest, and a complete-but-failing cohort discarded its checkpoint | Release the tail through the last answer-required question, confirm resumed generations against live answers, and retire a checkpoint only after a passing publication. |
| 18 | Non-converging resume | A failed turn resumed as a permanent failure, the released tail could exceed one budget, and the run preamble had no declared timeout | Resume only verified turns, release exactly one proof question, and bound every preamble step. |
| 19 | Proof question that cannot prove | The released question was chosen by operation, so a governed refusal left a resumed cohort unable to prove a generation, and a complete cohort that failed only its release criteria still discarded its checkpoint | Release a question an earlier run answered, retire only on the asserted release outcome, and reset the page after a deadline breach. |
| 20 | Detected but unrecoverable state | A checkpoint that mixed generations was persisted and then permanently refused, one file served every binding, and a failed page reset kept the run going | Discard an inconsistent checkpoint, key the file by the whole binding, and stop when the page cannot be reset. |
| 21 | Gate that never ran | The enforced tests typecheck resolved its project from the repository root and aborted the rest of the operator gate, and a truncated run discarded a valid checkpoint | Resolve the project path, pin the resolvable invocation, and discard only what a completed run contradicted. |
| 22 | Blocked cohort replayed forever | A complete cohort that passed every turn but missed its release criteria kept a checkpoint that republished the same block, and a page or checkpoint fault escaped without an artifact | Release the refusing answer-required turns, and turn a pacing or checkpoint fault into a governed stop reason. |
| 23 | Partly guarded question | Only the inter-question pacing wait was guarded, so a page fault during a retry wait or with pacing disabled still escaped without an artifact, and a budget stop could be reported as a failed context reset | Guard the whole question, skip the reset the budget made pointless, and name the question that ended the run. |
| 24 | Silent deploy and developer waits | The 900-second Container App health poll emitted nothing and then fell through its expired deadline as if it had converged, auto-pull ran `git fetch` and `git pull --rebase` with no timeout inside a 180-second loop, seven retrying workflow downloads declared a retry count but no cumulative window, and a resumed assurance cohort disclosed its restored turn count only in the final artifact | Emit one progress line per health poll and fail on the health deadline, bound every auto-pull remote call below its interval, declare `--retry-max-time` on every retrying download, and print one resume line before the cohort loop. |
| 25 | Unbounded validation stage | A validation stage ran under `Popen` and `wait()` with no deadline at all, so one hung gate blocked the queue and every push behind it indefinitely; round 24 also introduced a `timeout` around `git pull --rebase` that could leave a half-finished rebase in a developer tree, and the readiness probe retried inside a 60-second envelope with no per-request cap | Kill a stage that stops producing output for 30 minutes or outlives its 4-hour budget, report that kill as a distinct status instead of blaming the commit, advance a strictly-behind branch with a local fast-forward, and declare the readiness retry window. |
| 26 | Shared ref and late watchdog | Auto-pull compared and advanced against the default fetch head, which every process on the Git common directory overwrites, so a concurrent fetch could advance the branch onto an unrelated ref; the round 25 watchdog could also mark a stage killed after it had already exited successfully | Fetch into the per-branch remote-tracking ref and compare and advance against it, skip a kill once the stage has exited, and honor an expiry only when the stage really died from that kill. |
| 27 | Last unbounded validator waits | The validator ran local Git plumbing through a `subprocess.run` with no timeout, the roadmap agent waited without a bound after its own SIGKILL, and a fetch that failed for any reason was reported as a timeout | Bound the Git helper, bound the post-kill wait, and name the fetch failure the loop actually saw. |
| 28 | Deploy jobs with only a runner default | The protected Terraform and service deploy jobs declared no budget, so the six-hour runner default was their only bound and held the single deploy runner meanwhile, and the health verifier ran two unbounded local Python steps after its own deadline | Declare a job budget for both deploy jobs and bound the verifier and readiness-path steps. |

### Contract

- The assurance run budget is derived from the cohort size, floored at 5 minutes and capped at
  90 minutes, and an operator may override it inside declared bounds.
- Every turn is clamped to the remaining run budget, so budget exhaustion stops the run, leaves the
  last written checkpoint intact, and fails with an explicit stop reason instead of reaching an
  opaque harness timeout.
- The stalled-question deadline bounds one whole question including its retries, and the
  per-attempt deadline bounds one attempt. Each attempt reports the bound that actually
  truncated it, so `per_attempt_deadline_exceeded`, `stalled_question`, and
  `question_budget_exhausted` stay distinguishable in the artifact.
- A checkpoint resumes only when the source revision, workspace patch digest, target stack origin,
  evidence identity, and ordered cohort all match, and a corrupt, torn, or incomplete checkpoint
  restarts the cohort.
- A question that ends only because the run budget ran out is never persisted as a failure. The
  run stops with an explicit stop reason and leaves that question outstanding, so a resumed run
  retries it instead of inheriting a permanent failure the stack never caused.
- A question that ends because it stalled is a real failure. It is recorded with its own reason,
  the cohort continues, and it never reports itself as budget exhaustion. The artifact also
  discloses which question and attempts ended a budget-stopped run.
- The evidence identity covers the result schema, cohort seed, ordered question ids, and
  authentication mode. It excludes the per-run session id and the pacing, deadline, and retry
  knobs, because those change what a run costs rather than whether a completed answer is still
  valid evidence. Every retained result records the run that produced it, so a resumed cohort
  stays attributable and a result without that attribution cannot pass.
- A per-attempt deadline breach ends the question; only a retryable transport source or a
  transient turn error uses a remaining attempt.
- A run that answers nothing live never publishes as authoritative. A resumed run releases one
  question that an earlier run answered with a generation digest, so it re-answers a question that
  can prove the ontology release and principal manifest of the stack it reports. A cohort with no
  such stored answer releases its last answer-required question instead.
- Only a verified turn resumes. A failed turn is re-attempted rather than inherited, so one flaky
  turn cannot make a cohort permanently unpassable at a pinned revision, and a resume costs the
  proof question plus every question the earlier run left unverified.
- Every republished answer must be confirmed by the live turns. A resumed answer whose ontology
  release or principal manifest digest no live answer reproduces fails the cohort instead of
  publishing as a mixed-generation result set. A governed refusal discloses no generation, so it is
  neutral to this rule and is republished on its own terms.
- A cohort that passed every turn but missed its release criteria releases the answer-required turns
  that only refused, so a later run re-attempts them instead of replaying the same block.
- A completed cohort retires its checkpoint after the artifact is published and before the
  assertions, so a failed publish cannot destroy a complete cohort and a later run cannot replay
  one; a run that performs no live turn is reported as `interrupted` and never carries release
  authority, so it can never report a production-ready artifact.

The development-only local narrator can run the T1 dialogue-state proposer off the answer path when `FDAI_NARRATOR_DIALOGUE_STATE_T1_ENABLED` is set. It is bounded by the narrator timeout, degrades to the typed T0 fallback on any failure, and is not a diagnostic-channel capability or a source of development evidence. `semantic_turn_runtime.py` also forwards the request utterance to `semantic_done_event_data` so read-only behavior `code_artifacts` attach without changing the diagnostic channel.

## Related docs

| To learn about | Read |
|----------------|------|
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/deployment/developer-workflow-assurance.md) |
| Local and deployed runtime parity | [Runtime parity](dev-and-deploy-parity.md) |
| Repository validation commands | [Scripts reference](../../../scripts/README.md) |
| Deployment safety | [Deployment preflight](deployment-preflight.md) |
| Image scan and package pin drift | [Runtime Deployment Profiles](runtime-deployment-profiles.md) |
