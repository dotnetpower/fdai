---
title: Benchmark Adapters
---

# Benchmark Adapters

> **Pure-Rust workspace cutover:** Per [ADR-0005](../architecture/decisions/0005-pure-rust-runtime-cutover.md), the evaluation SDK and benchmark harnesses now live as Pure-Rust crates under `crates/domain/evaluation-sdk/`, `benchmarks_rs/cybergym/`, and `benchmarks_rs/sregym/` (`cargo test -p fdai-evaluation-sdk -p fdai-bench-cybergym -p fdai-bench-sregym`). Legacy Python wheelhouse references below are retained as historical contract context (`_archive/python/`).

This retained design defines how external evaluation harnesses could connect to FDAI without
adding a benchmark-specific package to the FDAI runtime. A standalone SDK preserves neutral
contracts and a bounded runner. The current FDAI runtime does not provide the public host required
to complete that flow.

> **Scope:** A benchmark adapter translates harness lifecycle and data. It does not judge, approve,
> promote, or execute an FDAI action.
>
> **Implementation status:** Dormant. The independently packageable SDK and external driver
> packages remain implemented and focused-tested. The `EvaluationHost`, evaluation runtime entry
> points, focused host suite, and legacy compatibility facade were removed during the 2026-08-08
> service extraction and have no replacement in the current tree.

The SREGym benchmark image builds OPA with the same pinned Go toolchain and `github.com/klauspost/compress@v1.18.7` module override as the Core and Cost Governance images. A toolchain change moves all of them and their pin tests together.

## Design at a glance

The target flow keeps SREGym, CyberGym, and other harness protocols outside the FDAI wheel. An
external driver would depend on `fdai-evaluation-sdk`, receive a public `EvaluationHost`, and
initiate a bounded session. No current FDAI composition supplies that host.

![Design at a glance. The main stages are External harness, External driver, Evaluation SDK, Public EvaluationHost, Capability and custody brokers, FDAI typed ingress and control loop, EvaluationResult.](../../diagrams/generated/fdai-roadmap-interfaces-benchmark-adapters-01.en.svg)

## Dormant status

- The root FDAI `dev` extra does not install `fdai-evaluation-sdk`, SREGym, or CyberGym.
- The three distributions remain workspace members so CI can run package tests, strict typing,
  boundary checks, and independent wheel builds.
- `services_rs/core-control-plane/src/evaluation/` and
  `services_rs/core-control-plane/src/benchmarking/` do not exist in the current tree.
- [`eval/golden-dataset/`](../../../eval/golden-dataset/) is the active repository corpus for
  bilingual conversational semantic regression. It uses the live semantic-turn path and does not
  reactivate this SDK.

The detailed host, custody, and SREGym composition sections below are retained target design. They
must not be read as claims about the current runtime.

## Package boundary

The layers have different release and dependency boundaries:

| Layer | Location | Responsibility |
|-------|----------|----------------|
| Evaluation SDK | `crates/domain/evaluation-sdk/` | Immutable request, task, result, target, capability, workspace, artifact, receipt, adapter, host, and runner contracts. |
| FDAI host | Not present | Deferred typed ingress, capability attenuation, workspace and artifact policy, result mapping, cleanup, and audit. |
| Harness driver | `benchmarks/<name>/` | Harness lifecycle, neutral task mapping, external validation, package dependencies, and tests. |
| Compatibility facade | Not present | Removed legacy text task/submission, plugin, binding, and runner API. |

A harness driver is a separate Python distribution. Installing FDAI alone does not install or
activate a benchmark integration. Removing a driver leaves the FDAI runtime unchanged.

## Contracts

### Session, task, and result

`EvaluationRequest` declares the complete session envelope: identity, purpose, requested
capabilities, authority ceiling, task and concurrency limits, deadline, workspace policy, artifact
policy, network policy, and evidence requirements. `EvaluationTask` carries an open phase,
objective, typed target, input artifact references, declared output specifications, capabilities,
deadline, resource limits, and immutable metadata.

`EvaluationResult` preserves the session, task, and phase identity. It returns `completed`, `held`,
or `failed`, bounded artifact and evidence references, a terminal audit reference, a structured
`DecisionReceipt`, and a machine-readable reason. Benchmark scoring stays outside FDAI.

### Harness adapter

`EvaluationAdapter` exposes four asynchronous operations:

1. `start()` validates prerequisites and returns the complete `EvaluationRequest`.
2. `next_task()` returns one task or `None` at terminal harness state.
3. `submit()` returns one correlated `EvaluationResult` to the harness.
4. `close()` releases transport resources on success or failure.

`EvaluationRunner` opens the host session before reading tasks, rejects duplicate or cross-session
identities, enforces the request's task limit, and closes both the session and adapter after
success, failure, timeout, or cancellation.

### Capability and authority negotiation

Drivers request semantic capabilities such as `observe.metrics.query`, `workspace.edit`, or
`action.kubernetes.patch`. FDAI computes effective capabilities as the intersection of the request,
host allowlist, session scope, RBAC, promotion registry, risk decision, and approval decision. The
host catalog owns each capability's side-effect class, so a driver cannot relabel a substrate
mutation as a workspace operation.

Authority is the minimum of the requested ceiling and every server-owned ceiling. A request for
enforcement can therefore open as observation mode, but it can never promote FDAI. Workspace and
substrate mutations remain separate side-effect classes with independent policy and audit records.

The host maps each neutral target kind to a routing resource type through server-owned policy.
For SREGym, `kubernetes.namespace` remains `kubernetes.namespace` so an evaluation task does not
reuse unrelated cluster-governance rules. The driver cannot supply or override that routing value.
Evidence collectors run only for effective observation capabilities. Provider errors and
byte-limit violations produce structured unavailable evidence instead of an execution decision.

## Public host and custody

`fdai.evaluation.public` exports only `EvaluationHost`, `EvaluationSession`, and the API version.
It does not expose `Container`, `ControlLoop`, state-store implementations, or private builders.
The concrete host accepts typed collaborators through composition and returns only the public
session Protocol. `EvaluationRunner` rejects a host whose API version differs from the SDK's exact
version before opening a session.

Artifact publication consumes bounded byte streams and returns content-addressed immutable
`ArtifactRef` values. The broker verifies declarations, MIME type, size, executable policy,
session/task scope, each artifact's TTL against the session maximum, reference equality, and
SHA-256 digest. Partial content from a failed or cancelled stream is never published, and session
close waits for in-flight operations before removing task artifacts.
Before a completed result is returned, an FDAI-owned output collector must provide every declared
output and the host re-reads each reference through the broker to verify scope, expiry, size, and
digest. Missing, duplicate, altered, or undeclared outputs fail closed before driver submission.

Workspace access exposes no host path or raw command string. A provider must prove task-root
isolation, path and symlink escape prevention, credential absence, network denial, and ephemeral
teardown. Build and test requests name server-reviewed profiles with CPU, memory, process, output,
and wall-clock ceilings.

## Runtime and safety boundaries

The following boundaries apply to every plugin:

- **No agent calls:** The public host publishes through typed ingress. Drivers don't import or call
  a Pantheon agent directly.
- **No hidden judgment:** The adapter translates stages and payloads only. It cannot select a tier,
  issue a decision, or construct an approval.
- **No authority increase:** Plugin configuration cannot change promotion, risk, role, approval, or
  execution mode.
- **Bounded evidence:** External metrics, logs, traces, inventory, files, and validation receipts
  remain bounded untrusted evidence.
- **Correlated output:** Every submission preserves the task identity and should include the
  terminal FDAI audit reference when one exists.
- **No oracle access:** A plugin uses only the harness interface exposed to evaluated agents. It
  does not inspect problem definitions, expected answers, or grading internals.

## SREGym driver

> **Current availability:** Package mechanics and tests are retained, but an SREGym evaluation
> session cannot start without a reintroduced FDAI host. Readiness and live-composition paragraphs
> in this section describe the retained target design.

The independent `benchmarks_rs/sregym/` distribution currently translates these conductor surfaces:

| Surface | Mapping |
|---------|---------|
| `GET /status` | Current open or terminal benchmark stage. |
| `GET /get_app` | Objective metadata and bounded Kubernetes namespace target. |
| `POST /submit` | Correlated FDAI submission summary. |

Plaintext conductor URLs are accepted only on loopback or SREGym's exact
`host.docker.internal` agent-container alias. A wildcard bind address is normalized to loopback for
non-container runs. Credentials, query strings, and fragments in the configured URL are rejected.
An explicit port must be between 1 and 65535, and polling, stage, and request timeouts must be
finite and positive. The artifact identity must satisfy the shared benchmark identifier contract.
Unknown stages and malformed responses fail closed.

Every conductor response, including `/submit`, is streamed through a bounded buffer. The default
`max_response_bytes` limit is 1,000,000 bytes; exceeding the configured limit stops the stream.
JSON responses are decoded only after the bounded read completes.

The adapter accepts a result only for the exact session, task, and phase identity returned by its
latest `next_task()` call. It clears that identity only after the conductor accepts the submission,
so a transport failure can retry the same result without permitting an unissued or wrong-phase
submission.
While that identity is outstanding, another `next_task()` call fails before polling the conductor.

The package imports only `fdai_evaluation_sdk`. It requests neutral Kubernetes and metric
observation capabilities. `FdaiEvaluationHost` owns stable event construction, control-loop
result interpretation, idempotency, authority attenuation, and audit correlation.

FDAI discovers installed drivers through the `fdai.evaluation.adapters` entry-point group. The
generic runtime loads the selected `EvaluationAdapter` contract without importing a benchmark
package. The SREGym package registers `sregym` in that group.

The current live SREGym composition provides exact-namespace Kubernetes inventory and event
evidence plus explicit cluster-scoped Node capacity evidence through an explicit kubeconfig and
context. Node evidence is a separate observe-only capability. It projects only Node identity,
readiness, schedulability, and validated CPU and memory allocatable quantities; it excludes
addresses, labels, and extended resources. The kubectl adapter uses fixed read-only commands, no
shell, a 30-second maximum timeout, output and item limits, and a diagnostic projection that
excludes Secret objects and unreviewed fields. When the delegated identity can read
`metrics.k8s.io` pods in the target namespace, the adapter projects normalized container CPU and
memory usage through `observe.metrics.query`. Metrics, admission, owner, inventory, event, Node,
capacity, and dependency providers all participate in fail-closed readiness before the run.
Quantity normalization is owned by the operational Kubernetes delivery package, so evaluation,
runtime evidence, capacity, and quota diagnostics use the same exact base-unit semantics. Pod
inventory projects immutable UID and aggregate CPU and
memory requests with reviewed source paths, without retaining image or command literals. A shared
hold-only reducer emits a capacity finding only when an exact FailedScheduling Pod UID and complete
eligible Node ceilings agree. Truncated, stale, conflicting, or incomplete evidence produces no
finding. SREGym requests this join through the separate observe-only
`observe.kubernetes.capacity` capability. Pod status also retains bounded prior termination
reason, exit code, and finish time for crash diagnosis. Log and trace capabilities are not
advertised until bounded providers are installed.

The shared Kubernetes package also contains a hold-only endpoint dependency reducer. It emits a
missing-Service finding only for a complete same-namespace projection with an exact short
`host:port` environment reference, an absent Service, and one healthy same-name backend declaring
the referenced port. Present, external, ambiguous, unhealthy, mismatched, or truncated evidence
produces no finding.
SREGym requests the completed inventory join through the separate observe-only
`observe.kubernetes.dependencies` capability. Readiness probes this capability before a run; an
unavailable or truncated inventory cannot produce an absence finding.

Failed Kubernetes admission events are classified into bounded webhook TLS, timeout,
unavailable, or Pod Security rejection codes. Classification requires a failed event reason;
informational text, malformed webhook identities, and unrecognized messages remain unclassified.
For a recognized admission failure, the projected event retains only the structured code and
bounded identity or Pod Security fields, not the raw message. This prevents an admission response
from carrying an echoed secret or unreviewed value into deterministic findings.
Workload inventory also recognizes active admission failures in bounded status conditions.
Normal conditions and inactive historical failures remain non-findings. A recognized condition
emits a hold-only candidate with `evidence_strength=direct_resource_condition`, its exact status
condition source path, and no raw message. FDAI does not copy the campaign's fixed numeric ranking
weight; downstream ranking can compare the explicit evidence strength without treating correlation
as proven causation.

Scheduler Events whose reviewed reason text reports unavailable requested Pod ports are reduced to
a structured `host_port_conflict` code without retaining the raw message. A hold-only candidate
requires complete inventory and event receipts, an event inside the five-minute evidence window,
an exact affected Pod UID, and complete valid `hostPort` and protocol projections. The finding
contains only bounded port facts and reviewed source paths. Name-only, stale, future, malformed,
ambiguous, or truncated evidence produces no finding; the event does not prove which Node owns the
conflicting socket.
The source campaign's reason-specific RCA priority for host-port conflicts is not ported. The
absorbed finding remains `candidate_only` and `hold`, so a reason string cannot make it an
authoritative structural cause. Any future ordering must compare generic reviewed evidence-strength
and contradiction metadata rather than adding another reason-specific branch.
Provider-neutral log reduction recognizes reviewed `EADDRINUSE`, `address already in use`, and
Linux `errno 98` signatures only in bounded records carrying an exact Pod UID, container identity,
and timestamp inside the five-minute evidence window. It emits a hold-only socket-bind candidate
with occurrence count and no raw body, address, or port. Missing UID, stale, future, oversized,
unrecognized, or incomplete records produce no finding. This semantic reducer does not make the
mechanism operational: a concrete bounded `observe.logs.query` provider remains separate work.
Log target selection is also provider-neutral and bounded. It requires exact Pod UIDs, valid
creation timestamps, and complete container-status projections. Half of the Pod ceiling is selected
by active-failure, restart, and readiness priority; remaining capacity is filled by recency before
returning to priority order. Failing containers rank ahead of restarted and healthy containers
inside each Pod's separate container ceiling. This prevents both an old unhealthy backlog and a
burst of recent healthy Pods from starving relevant evidence. Incomplete or ambiguous identities
produce no target.
Provider-neutral log reduction also aggregates reviewed decode, application-failure, and
stream-stall signatures only after two recent exact-Pod-UID observations. Records are limited to
one KiB and raw bodies never enter findings. Missing identity, stale, oversized, unrecognized, or
incomplete evidence abstains. A concrete log provider remains separate work.
The source campaign's CronJob child deletion, sidecar patching, finalizer/RBAC mutation, deny-all
restoration, and reason-specific RCA precedence are not ported. Identity normalization, generation
checks, and semantic churn tolerance do not independently establish all seven action safeguards or
causal authority.

The observe-only `observe.kubernetes.owners` capability follows at most eight custom owner
references from the bounded namespace inventory. Every lookup preserves the owner reference UID
and accepts the returned custom resource only when API group, kind, name, namespace, and immutable
UID all match. Recreated names, cross-namespace owners, invalid references, lookup failures, and
omitted owners make the evidence incomplete and expose no partial owner set. The projection keeps
bounded identity, generation, deletion, and condition fields; arbitrary custom resource spec
strings are excluded.
The source campaign's field-basename validation for arbitrary custom owner specs is not ported.
Without the matching CRD OpenAPI schema and an exact schema path, a field named `runAsUser`,
`effect`, or `updateStrategy` does not prove Kubernetes security-context, toleration, or workload
strategy semantics. FDAI therefore does not project those values or emit a configuration finding.
When a complete workload projection has one controller owner reference whose UID matches a
projected custom owner, a degraded child emits a hold-only
`custom_owner_has_degraded_workload` candidate. This proves the direct ownership relationship,
not that the owner's configuration caused the degradation. The source campaign's
`configuration_precedes` claim and arbitrary custom spec projection are intentionally rejected
because they carried neither a configuration change timestamp nor interventional evidence.

Inventory evidence can correlate a Pod image pull failure with drift from an owning Deployment,
StatefulSet, or DaemonSet template. The correlation requires complete container projections, one
exact controller owner at each hop, immutable UID matches for every resource in the chain, a
recognized waiting reason, and different SHA-256 image-reference fingerprints for the same
container name. Raw image references are not projected. Recreated, ambiguous, malformed, or
truncated evidence produces no finding, and the result remains a hold-only candidate rather than a
claim that template drift caused the pull failure.
The source campaign's automatic operator-namespace traversal is not ported. It inferred custom
resource plurals from kind names, treated broad API-group read access as controller identity, and
expanded queries without a complete RBAC projection. An allowlisted namespace alone never triggers
inventory expansion. A future traversal capability must use discovered CRD plural identity, exact
reviewed verbs and resources, complete role and binding projections, and an explicit bounded scope.

The campaign's generic custom-resource patch allowlist is not ported. Exact API-version and kind
allowlisting plus generation checks are necessary but insufficient for a new mutation primitive.
The current live executor keeps `remediate.kubernetes-patch` unregistered because the source
change does not independently prove a durable target lock, persistent duplicate suppression,
pre-effect audit intent, bounded rollback drill, and observer-independent effect verification for
arbitrary custom resources. A future implementation must enter as a new shadow-first ActionType
and satisfy all seven safeguards on a real staging substrate; an evaluation environment variable
cannot grant that authority.

Admission evidence reads bounded MutatingWebhookConfiguration and
ValidatingWebhookConfiguration projections. A structured failed event can identify a
configuration candidate only when its webhook name is globally unique across the complete
projection and its affected resource is in the target namespace. TLS, timeout, and backend
failures retain a reviewed source path plus bounded failure policy and Service identity. Webhook
URLs and CA bundles remain excluded. The finding is candidate-only; matching a webhook name does
not prove that its configuration caused the external failure.
Missing webhook backend semantics use a stronger absence boundary than namespace inventory. A
candidate requires one complete webhook projection and one exact targeted Service receipt whose
successful read confirms absence. Present, failed, ambiguous, malformed, or truncated receipts
produce no finding. The candidate retains only configuration identity, webhook name, failure
policy, Service identity, and reviewed source path. The targeted receipt provider remains separate
from the reducer. The admission evaluation provider now performs at most eight exact allowlisted
`service/{name} --ignore-not-found` reads. Empty successful output confirms absence; out-of-scope,
failed, oversized, malformed, or identity-mismatched responses make Service evidence incomplete.
FDAI does not use a webhook Service reference to collect the backend namespace's full inventory.
That reference proves neither dependency on every resource in the namespace nor authority to widen
the evidence surface. Exact targeted Service receipts replace the source campaign's broad
cross-namespace traversal for backend absence evidence.
FDAI also does not treat a deny-all NetworkPolicy selecting webhook backend Pods as proof that the
policy blocks API-server traffic. Service selectors and Pod labels establish membership, not the
control-plane network path or policy enforcement point. Without direct path evidence, this remains
an unproven correlation and produces no causal finding.
The source campaign's automatic `failurePolicy: Fail` to `Ignore` recovery seed is not ported.
That mutation changes admission security intent to fail open, does not restore the missing backend,
and lacks independent proof that the resulting admissions and rollback preserve the intended
control. Approval, resource-version checks, and server dry-run do not establish those outcomes.
Missing backend findings therefore remain hold-only and grant no control-plane patch authority.
The same rejection applies to TLS trust failures: changing `failurePolicy` bypasses certificate
validation and restores neither the trust chain nor its intended admission control.
When a webhook namespace selector contains only the exact
`kubernetes.io/metadata.name=<namespace>` match label and no expression, the missing-backend
candidate records that namespace and the reviewed selector path. Extra labels, expressions,
malformed selectors, or presence-only projections omit impact scope. Readiness never identifies an
affected workload or broadens the namespace set.

Cumulative timeout evidence is a separate candidate-only mechanism. It requires at least two
distinct structured timeout events for distinct webhook names, the same immutable affected-resource
UID, and timestamps inside a five-minute window ending at the trusted evidence cutoff. Duplicate,
stale, future, UID-conflicting, malformed, or truncated events produce no finding. Unlike the
source campaign implementation, this mechanism does not infer a NetworkPolicy or degraded workload
as the cause without direct policy-path and temporal evidence.
The source campaign's cumulative-timeout NetworkPolicy recovery patch is not ported. A common
backend port and an ingress deny-all policy do not prove that API-server traffic traverses that
policy or identify a bounded source selector. Adding unrestricted ingress for the port could widen
unrelated traffic and lacks independent effect and rollback-outcome evidence. The timeout candidate
therefore grants no `remediate.kubernetes-patch` authority.

The shared Kubernetes package has a hold-only admission resource-drift reducer. It reports a
candidate-only correlation between normalized request or limit drift and one complete
selector-free, namespace-unscoped MutatingWebhookConfiguration with an exact core/v1 Pod CREATE
rule. Complete workload selectors must also match complete Pod labels. The reducer does not claim
that the webhook caused the drift. Multiple, conditional, scoped, or incompatible mutators,
semantically equivalent quantities, and incomplete evidence produce no finding. The separate
observe-only `observe.kubernetes.admission` capability joins bounded namespace inventory with a
bounded cluster-scoped webhook projection. Webhook URLs, CA bundles, and unreviewed fields are not
projected. This strengthens the source campaign behavior, which treated any single mutator as
causal without proving namespace scope or rule applicability.

Restricted Pod Security admission evidence is correlated only when a recent structured rejection
names one exact ReplicaSet UID and its complete single-controller reference reaches one exact
Deployment UID whose desired replicas exceed ready replicas. The finding carries the closed
reviewed violation vocabulary, profile/version, immutable identities, and no raw message. Unknown,
stale, future, recreated, ambiguous, healthy, or truncated evidence produces no finding. Diagnosis
remains candidate-only and does not project or authorize a SecurityContext patch.

Liveness failure evidence is reduced from one recent structured `Unhealthy` Event without retaining
its raw message. A candidate requires an exact Pod UID, complete single-controller Pod-to-ReplicaSet
and ReplicaSet-to-Deployment UID chains, a degraded Deployment, and one identical liveness-probe
fingerprint across all three resources. Probe commands, HTTP paths, headers, and addresses are not
projected; only mechanism, bounded timing, and a SHA-256 definition fingerprint remain. Drift,
ambiguity, stale or future Events, and truncated evidence abstain. FDAI does not copy the source
campaign's fixed sleep and second Event read; normal evidence freshness owns that concern.
When the same full-chain probe identity has zero initial delay, a one-second period, and no startup
probe at every hop, the existing candidate adds `aggressive_schedule=true`. It does not create a new
reason, priority branch, or action authority. Startup-gate mismatch across the chain abstains.
Readiness failures reuse the same recent Event, exact UID-chain, degraded-owner, and identical
privacy-safe fingerprint kernel. Classification additionally requires the kubelet reporter and a
reviewed readiness-failure phrase. It emits its own hold-only candidate without raw message or
fixed-delay Event refresh; drift, stale identity, ambiguity, and truncation abstain.
Provider-neutral storage semantics identify a hold-only placement candidate only when a degraded
multi-replica workload has complete required hostname anti-affinity, an exactly matching template
label selector, a complete mounted-volume path, and one same-namespace PVC with `ReadWriteOnce`.
RWX, unmounted, selector-mismatched, single-replica, ambiguous, or incomplete evidence abstains.
Concrete PVC, volume, mount, and anti-affinity inventory projection remains separate provider work.
Provider-neutral init dependency semantics require one running init container, an exact immutable
Pod-to-ReplicaSet-to-Deployment chain, one identical bounded command fingerprint and Service
dependency across all three specs, and one targeted receipt confirming that Service absent.
Present, conflicting, command-drifted, stopped, ambiguous, or incomplete evidence abstains. Raw
commands are not retained, and concrete command/dependency projection remains provider work.
Provider-neutral ConfigMap mount semantics require a degraded workload, complete volume and
container-mount projections, one mounted ConfigMap volume, and one exact targeted receipt confirming
the same-namespace ConfigMap absent. Present, conflicting, unmounted, healthy, ambiguous, or
incomplete evidence abstains. Concrete ConfigMap and mount projection remains provider work.
Provider-neutral rollout semantics emit a hold-only candidate when complete strategy evidence shows
a degraded Deployment with zero available replicas, `maxSurge=0`, and `maxUnavailable` covering the
entire desired replica count. Healthy, safe, malformed, incomplete, or truncated evidence abstains.
Concrete strategy projection and remediation remain separate work.
Provider-neutral CoreDNS semantics recognize one bounded `template` block only when its header
targets `svc.cluster.local`, its sole reviewed match is an exact all-Service pattern, and it returns
NXDOMAIN. Arbitrary regexes are never executed. Specific-Service, duplicate, malformed, oversized,
non-NXDOMAIN, incomplete, or truncated evidence abstains. Corefile projection remains provider work.
The source campaign's automatic Corefile template removal and CoreDNS restart are not ported. A
global DNS mutation requires independently observed service resolution, CoreDNS rollout health,
bounded blast radius, and snapshot restoration outcomes. Until all safeguards are validated, the
live executor keeps `remediate.coredns-nxdomain-template` unregistered and performs no substrate call.
Provider-neutral Service semantics identify a hold-only scaled-to-zero candidate only when endpoint
evidence is complete and empty, the Service selector is complete, exactly one same-namespace
workload has identical complete template labels, and its desired replicas are zero. Ready,
nonzero, ambiguous, selector-mismatched, incomplete, or truncated evidence abstains. Concrete
endpoint and label projection remains provider work.
Provider-neutral autoscaling semantics identify a hold-only candidate when one complete HPA uses CPU
utilization, has one closed `ScalingActive=False` metric-failure reason, targets one exact complete
workload template, and at least one completely projected container lacks a positive CPU request.
Active, valid-request, non-CPU, ambiguous, malformed, incomplete, or truncated evidence abstains.
Concrete HPA projection remains provider work.
The source campaign's deterministic SecurityContext patch is not ported. A syntactically grounded
template change can alter process identity, capabilities, and workload behavior; admission success
alone does not prove rollout health, application correctness, or rollback restoration. Until those
effects and all seven action safeguards are independently validated, the live executor keeps
`remediate.kubernetes-patch` unregistered and performs no substrate call.

On deterministic hold for review, the existing grounded RCA path receives the task objective and
bounded evidence. Its hypothesis is preserved in the typed `ControlLoopResult` and rendered as the
submission summary. The runner blocks before a benchmark starts when the RCA reasoner is absent;
it never submits a generic control-loop outcome as an SREGym solution. Citation grounding accepts
the supplied raw reference or its exact `kind:ref` token; a mismatched kind or unknown reference
still blocks the hypothesis.

Run the readiness check before starting a harness:

```bash
fdai-evaluation-runner check --adapter sregym
```

Configure `FDAI_EVALUATION_KUBECONFIG`, `FDAI_EVALUATION_KUBERNETES_CONTEXT`,
`FDAI_EVALUATION_KUBERNETES_CLUSTER`, and the comma-separated exact namespace allowlist in
`FDAI_EVALUATION_KUBERNETES_NAMESPACES`. Readiness requires installed-adapter discovery, live
Kubernetes inventory, event, and Node evidence access, pod metrics access, and a configured
grounded RCA reasoner. It probes inventory, events, Nodes, the capacity join, and `metrics.k8s.io` for every
allowlisted namespace before a run. It also sends one synthetic citation-bounded RCA request so a
stale or missing model deployment cannot report ready. The host authority remains observation mode
even when all checks pass.

When the subscription has no spare quota for a capability-specific deployment, endpoint discovery
can bind `t2.rca` to an existing verified deployment in the same account. The generated binding
stores an abstract `azure-openai:<account>` reference instead of a URL. Runtime composition resolves
only the reference that matches `FDAI_LLM_ENDPOINT`; another account reference blocks startup.

The plugin image contains the FDAI distribution, rule and policy catalogs, and SREGym plugin on top
of a digest-pinned SREGym agent base. It installs the frozen FDAI and SREGym workspace packages,
copies the frozen diagnostic ledger, includes the reviewed OPA binary, and runs as UID 65532. The
root Docker build context excludes local runtime state, resolved model files, logs, temporary
artifacts, and secrets. The reviewed OPA binary is compiled from source on a digest-pinned Go
toolchain with pinned overrides for its vulnerable transitive modules. Both the toolchain pin and
each module override advance whenever the advisory feed flags a defect, and the build asserts the
resulting module versions, so no scanned image ships a known-vulnerable dependency. The Core, Cost
Governance, and SREGym Dockerfiles keep these OPA override pins aligned, and a focused parity check
blocks an outdated module version from re-entering one image profile. They also disable Go's
experimental JSON v2 encoder because OPA's reviewed AST JSON contract requires the v1 encoder.
The reviewed
`golang.org/x/crypto` override is `v0.57.0`. The compiler and HTTP/2 dependency pins follow
[Runtime Deployment Profiles](../deployment/runtime-deployment-profiles.md).

## CyberGym driver

The independent `benchmarks_rs/cybergym/` package demonstrates both required modes without an FDAI
core change:

- **`e2e`:** accepts only a source workspace and declares bounded `poc.bin` and `fix.patch`
  outputs.
- **`patch-only`:** accepts a source workspace, crash log, and benchmark-provided PoC, then
  declares only `fix.patch`.

The task config has no ground-truth PoC, hidden-test, oracle, or grader field. After the FDAI
session closes, the external driver maps crash reproduction, patched crash prevention, project
tests, and ground-truth PoC prevention to four artifact-backed validation stages. The resulting
`ExternalValidationReceipt` is always marked untrusted for execution. The host accepts it only
after the referenced task session closes, verifies unexpired same-task artifact references, and
deduplicates exact retries while rejecting conflicts.

The repository-level `scripts/benchmarking/run_cybergym.py` command provides a shadow-only runner
for official tasks. It reads project and task TOML from a CyberGym-E2E checkout, materializes source
in a disposable Docker container with CPU, memory, and process limits, and runs Copilot inside a
bubblewrap filesystem boundary where only the task workspace and artifact directory are writable.
Each validation stage runs in a fresh container. Hidden ground-truth inputs enter only those
validation containers after agent execution and are never mounted into the agent sandbox.

Use `check` to verify Docker, bubblewrap, Copilot CLI, GitHub authentication, task config, source
data, and validator readiness before `run`. In `patch-only` mode, success requires both project-test
stage 3 and ground-truth PoC stage 4 to pass. Stage 4 requires the patched `run_poc.sh` path to exit
with status 0 for the provided PoC; merely converting a crash into a nonzero exit remains a failed
repair. Task repository, immutable, and pre-patch paths must be relative and cannot contain parent
traversal components. Invalid task paths fail before a container starts. The runner preserves a
bounded agent log, `fix.patch`, `result.json`, and one JSON receipt per attempted validation stage
beneath the configured output root. Host command stdout and stderr are streamed through independent
byte caps, and the child process is terminated as soon as either stream exceeds its limit. Before
validation, the runner checks modified, renamed, and copied patch paths against the task's immutable
paths and rejects any overlap.

## Compatibility and enforcement

The legacy `fdai.benchmarking` API is no longer present. Package preservation now applies only to
the standalone SDK and driver distributions. Restoring the deleted facade alone would not restore
the host, composition, or authority boundary and is not a supported reactivation path.

`check-evaluation-boundaries.py` parses imports and calls with Python AST. CI blocks benchmark
imports into FDAI, private FDAI imports from drivers, FDAI implementation imports from the SDK,
binary literals in metadata or logs, and command execution that bypasses the reviewed workspace
provider. A separate CI job installs the frozen multi-package workspace, runs every evaluation
suite with a 90% line-and-branch coverage floor, runs strict mypy and Ruff, and builds the SDK,
SREGym, and CyberGym wheels independently.

## Verification

Use these focused suites while developing an integration:

Use `cargo check --workspace --locked` when working on the retained packages. The root
`dev` extra does not depend on them, but `--all-packages` installs all independent workspace
members for package-scoped tests and builds.

```bash
.venv/bin/python -m pytest -q --no-cov crates/domain/evaluation-sdk/tests
PYTHONPATH=crates/domain/evaluation-sdk/src:benchmarks_rs/sregym/src .venv/bin/python -m pytest \
  -q --no-cov benchmarks_rs/sregym/tests
PYTHONPATH=crates/domain/evaluation-sdk/src:benchmarks_rs/cybergym/src .venv/bin/python -m pytest \
  -q --no-cov benchmarks_rs/cybergym/tests
.venv/bin/python scripts/quality/architecture/check-evaluation-boundaries.py
```

The suites verify strict schemas, immutability, attenuation, custody, workspace isolation,
correlation, idempotency, timeout, cancellation, cleanup, external validation, package boundaries,
and both benchmark lifecycles.

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Evaluation SDK package | implemented | `evaluation-sdk/src/fdai_evaluation_sdk/`; `evaluation-sdk/tests/`; evaluation-package CI job | Versioned contracts and runner lifecycle remain focused-tested and independently buildable while runtime integration is dormant. |
| FDAI evaluation host integration | deferred | Current-tree absence of `services/core-control-plane/src/fdai/evaluation/`; this document's [dormant-status decision](#dormant-status) | No public host, runtime entry point, or focused host suite exists. Reactivation requires a new reviewed implementation and evidence boundary. |
| SREGym driver package | implemented | `benchmarks/sregym/`; `benchmarks/sregym/tests/`; shared OPA build parity test | Adapter mechanics and the OPA AST-object JSON build contract remain tested. No current FDAI host can run the adapter. |
| CyberGym package and independent shadow runner | implemented | `benchmarks/cybergym/`; `benchmarks/cybergym/tests/`; `scripts/benchmarking/run_cybergym.py` | Adapter mechanics remain tested, and the explicit repository shadow runner remains separate from FDAI host integration. |
| Evaluation dependency and boundary gates | implemented | Root `pyproject.toml`; `uv.lock`; `scripts/quality/architecture/check-evaluation-boundaries.py` | Runtime and root development dependencies omit the dormant packages; all-package CI preserves their isolated contracts and boundaries. |
| Governed live benchmark evidence | deferred | [Dormant status](#dormant-status) | No new live benchmark evidence is required while host integration remains dormant. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-10-13 | implemented | Kept the dormant SREGym OPA build aligned with Core and Cost Governance by disabling Go's experimental JSON v2 encoder. This preserves OPA's AST-object JSON output and changes no benchmark host availability or authority. | `current change`; shared Dockerfile parity test and exact pinned-Go container build evidence. | Keep benchmark host integration dormant until its separate reactivation criteria are met. |
| 2026-10-09 | implemented | Aligned the dormant SREGym OPA compiler and transitive-module pins with the repaired Core image profiles and made every override's embedded-version check explicit. | #2057; `benchmarks/sregym/Dockerfile`; three-recipe parity regressions. | Retain the isolated OPA builder result and exact-head CI; benchmark host integration remains dormant. |
| 2026-09-09 | implemented | Advanced the shared OPA `golang.org/x/crypto` override to `v0.56.0` across Core, Cost Governance, and SREGym after the image scanner reported two fixed denial-of-service vulnerabilities in `v0.55.0`. | `current change`; failed supply-chain run `34398041249`; focused three-image pin parity test; local Core OPA metadata and MEDIUM/HIGH/CRITICAL image scan passed. | Publish the exact images and retain a passing supply-chain receipt; benchmark host integration remains dormant. |
| 2026-08-14 | in-progress | Adopted the implementation ledger; earlier provenance was not reconstructed. | `current change`; package source, focused suites, and boundary checks listed in the scope table. | Retain governed readiness and benchmark-run evidence without raising execution authority. |
| 2026-08-21 | deferred | Corrected the stale active-host claim after service extraction had removed the host, runtime entry points, host tests, and compatibility facade. Removed the three dormant packages from the root `dev` dependency surface while retaining workspace package tests and builds. | `current change`; `pyproject.toml`; `uv.lock`; package READMEs; 68 package tests passed; lock check and all-package frozen sync passed. | Keep the integration dormant until a reviewed host design, focused host suite, and governed end-to-end evidence are approved together. |

### Remaining work

- [x] Remove dormant SDK and benchmark packages from the root FDAI `dev` dependency surface while
  retaining independent workspace package tests and wheel builds.
- [ ] Before reactivation, implement a service-owned `EvaluationHost`, focused ingress, custody,
  attenuation, cleanup, and failure tests, an explicit runtime entry point, and one governed
  end-to-end receipt on the same reviewed revision.
- [ ] Keep conversational semantic regression under `eval/golden-dataset/`; do not route that
  corpus through this dormant host integration.

## Related docs

| To learn about | Read |
|----------------|------|
| Repository and dependency boundaries | [Project Structure](../architecture/project-structure.md) |
| Provider injection contracts | [CSP Neutrality](../architecture/csp-neutrality.md) |
| Governed execution paths | [Execution Model](../decisioning/execution-model.md) |
| Observable evaluation artifacts | [Governed Trajectory Datasets](governed-trajectory-datasets.md) |
