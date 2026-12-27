# AKS Outbound Connector Deployment Proposals

This document covers how FDAI proposes a way to install the observer that watches a private AKS cluster from the
inside. Enrollment, transport, and the observer itself are in [AKS Outbound Connector](aks-outbound-connector.md).

> **Current state (checked 2026-12-27):** Core can work out and check a proposal when somebody asks for one through
> its API. No part of FDAI asks by itself: a discovered private cluster doesn't create a proposal, and the Console
> shows none. Signed evidence from separate verifiers isn't built either. The removed Python version did both; see
> [the version before the Rust correction](https://github.com/dotnetpower/fdai/blob/236701bc117adc5858dcdcfc376e782ce4c2abbe/docs/roadmap/architecture/aks-outbound-connector-deployment-proposals.md).

## Design at a glance

1. Somebody describes the cluster: network, subscription, identity support, and node pools.
2. Core returns the possible ways to install the observer, in order, with what is missing for each.
3. A person chooses one. Core builds a plan with a digest and checks it again before use.
4. The person applies the files. Core never installs anything.

## Constraint-based deployment proposals

The code is `recommend_runtime_deployment_options` in
`crates/core/fdai-domain-core/src/aks_outbound_connector/part2_audit_azure_iam_posture.rs`. It uses only the facts
in the request.

| Decision | How it is made |
|----------|----------------|
| Way to install | GitOps, a runner that is already in the network, the managed deployment host, or one Run Command |
| Way to reach Core | An internal load balancer, a peered network with one, or a Private Link service |
| Sign-in | Workload identity when the cluster supports it and belongs to the same tenant, otherwise certificates that renew themselves |
| Network rules | Cilium rules when the cluster uses Cilium, otherwise standard Kubernetes rules |
| Rights in the cluster | A list of allowed reads, limited to namespaces |

Each option lists its blockers, its disadvantages, and the resources that have to exist first. A fact that is missing
is named as missing and never guessed.

### Implemented proposal boundary

Core serves these routes (`services_rs/core-control-plane/src/aks_outbound_connector.rs`). They need the control token
of the operator and always answer with `execution_authority: false`.

| Route | Result |
|-------|--------|
| `POST /v1/connector/runtime/recommend` | The options |
| `POST /v1/connector/runtime/configure` | A plan with a digest for the chosen option. Core keeps the newest plan of a cluster. |
| `POST /v1/connector/runtime/verify-plan` | Whether a plan still fits the described cluster |
| `GET /v1/connector/runtime/plans/{cluster_ref}` | The kept plan |
| `POST /v1/connector/render` | The Kubernetes files, checked by a separate guard |
| `POST /v1/connector/preflight/capacity` | Whether a node has room |
| `POST /v1/connector/audit/iam` | Azure rights that are wider than needed |

The Console has a page to enroll an observer, but no page for these routes.

### Authenticated read preflight

**Not built.** The design was a signed statement from a separate verifier about what the observer may read. In Rust,
the observer itself finds this out: a read that the cluster refuses is reported as a gap.

### Capacity and storage preflight

The capacity check works with the nodes and Pods in the request. It respects node selectors, taints, tolerations, and
room for CPU, memory, and Pods. A missing amount stops the check. The result doesn't reserve room and doesn't prove
that Kubernetes will accept the Pod.

A check of storage isn't built. The recommended observer runs as a Deployment and needs no storage. The other shape,
a StatefulSet, asks for a volume of 1 GiB.

### Artifact preflight

**Not built.** The image is given by the person. A production plan should use an image named by digest from a signed
release.

### Gateway admission preflight

An enrolled observer can call a signed test route before it sends anything. The answer proves that the network path
and the signature work at that moment. It proves nothing about the network rules in general.

### Operator delivery contract

**Not built.** The design was that Core publishes each proposal, that the Console shows it until it expires, and that
Teams or Slack get one message without any button. Rules for that: a proposal expires, a repeated message changes
nothing, an older one never replaces a newer one, and a message never installs or approves.

## Related docs

| To learn about | Read |
|----------------|------|
| Parent design | [AKS Outbound Connector](aks-outbound-connector.md) |
| Delivery status and remaining work | [Implementation ledger](../../roadmap-implementation/architecture/aks-outbound-connector-deployment-proposals.md) |
