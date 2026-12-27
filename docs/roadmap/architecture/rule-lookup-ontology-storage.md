---
title: Rule Lookup Ontology Storage
---
# Rule Lookup Ontology Storage

This document owns the storage, relational schema, and boot/reload design for the
rule-to-decision lookup ontology. The layered lookup pipeline remains in
[llm-strategy.md](llm-strategy.md#rule-to-decision-lookup-pipeline).

## Implementation status

| Area | State in Rust (2026-12-27) |
|------|----------------------------|
| Catalog files as the source of rules and the ontology | Built. Core reads the catalog at startup, compares its digest with the stored one, and writes the projections to PostgreSQL ([`catalog_sync.rs`](../../../services_rs/core-control-plane/src/catalog_sync.rs)). |
| Typed instances in PostgreSQL | Built. The observers write `ontology_resource`, `ontology_link`, and `ontology_finding`. |
| Rule evaluation | Built without the dispatch indexes of this design. Core evaluates the policies of the active rules against the inventory in batches with OPA. |
| Learned actions (L2), embeddings (L3), and the T2 result cache (L4) | Tables only. Migrations create `learned_action`, `ontology_embedding`, and `t2_cache`, but no Rust code reads or writes them. |
| Atomic reload with the previous index kept for replay | Not built. A new catalog arrives with a new release and a restart. |

The dated history is in the
[implementation ledger](../../roadmap-implementation/architecture/rule-lookup-ontology-storage.md).
## Ontology Storage Layout

The ontology adds **no new datastore**. Every artifact lands in one of three existing
surfaces the minimum inventory already provisions
([deploy-and-onboard.md](../deployment/deploy-and-onboard.md#azure-resource-inventory-minimum-set)):
**Git** (catalog-as-code), **PostgreSQL + pgvector**, and **Key Vault**.

| Artifact | Nature | Storage | Path / table |
|----------|--------|---------|--------------|
| `ObjectType` / `LinkType` / `ActionType` definitions | static, versioned, reviewed | **Git** | `shared/contracts/ontology/*.json`, `rule-catalog/schema/*.json` |
| `Rule` instances (with ontology dispatch fields) | static, versioned | **Git** | `rule-catalog/rules/*.yaml` |
| Assignments / Exemptions / Overrides | static, versioned | **Git** | `rule-catalog/{assignments,exemptions,overrides}/` |
| Compiled dispatch indexes (`applies_to`, `triggered_by`) | derived at boot | **In-memory** | `trust-router`, `t0-deterministic` sidecars |
| `Resource` instances (observed inventory) | discovered at runtime | **PostgreSQL** | `ontology_resource` |
| `Signal` instances (raw events) | transient | **Event Hubs Kafka topic** in flight; only correlation window state persists | queue + `signal_correlation` |
| `Finding` instances (rule matches) | audited, persistent | **PostgreSQL** | `ontology_finding` + `audit_log` |
| `Link` instances (Signal→Resource, Finding→Finding, Resource→Resource `contains` / `attached_to` / `depends_on`, ...) | runtime + audit | **PostgreSQL** | `ontology_link` |
| Learned actions (L2) | persistent, catalog-version scoped | **PostgreSQL** | `learned_action` |
| Embeddings (L3) | persistent, HNSW-indexed | **PostgreSQL + pgvector** | `ontology_embedding` |
| T2 result cache (L4) | TTL-bounded | **PostgreSQL** | `t2_cache` (partition by `catalog_version`) |
| Audit chain | append-only, hash-chained | **PostgreSQL** | `audit_log` |
| `resolved-models.json` | runtime config | **Key Vault** | (see [Model Provisioning and Lifecycle](llm-strategy.md#model-provisioning-and-lifecycle)) |

**Single-store default (MUST)**

PostgreSQL Flexible + pgvector is one store, one backup path, one operational surface.
A dedicated graph database (Neo4j / AGE) is **not** provisioned - the runtime traversals
we need (`Signal → Rule` via `triggered_by ∩ applies_to`) are two indexed intersections,
covered by B-tree + GIN indexes. Re-evaluate at Phase 4 only if measurement shows
multi-hop causal queries exceed relational latency budgets on the same scenario set.

**Schema sketch** (illustrative): the authoritative current shape is the sequence of SQL files under
[`migrations/`](../../../migrations). The sketch explains the ownership and
query model; operators should use the migrations for exact columns, constraints, and types.

```sql
CREATE TABLE ontology_object_type (
  name               text PRIMARY KEY,
  version            text NOT NULL,
  key_field          text NOT NULL,
  properties         jsonb NOT NULL,
  description        text,
  created_at         timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE ontology_link_type (
  name               text PRIMARY KEY,
  version            text NOT NULL,
  from_type          text NOT NULL REFERENCES ontology_object_type(name),
  to_type            text NOT NULL REFERENCES ontology_object_type(name),
  cardinality        text NOT NULL,
  description        text,
  created_at         timestamptz NOT NULL DEFAULT now(),
  is_transitive      boolean NOT NULL DEFAULT false,
  is_causal          boolean NOT NULL DEFAULT false,
  temporal_order     boolean NOT NULL DEFAULT false,
  order_by_property  text
);

CREATE TABLE ontology_resource (
  id                 text PRIMARY KEY,
  object_type        text NOT NULL REFERENCES ontology_object_type(name),
  properties         jsonb NOT NULL DEFAULT '{}'::jsonb,
  created_at         timestamptz NOT NULL DEFAULT now(),
  updated_at         timestamptz NOT NULL DEFAULT now(),
  revision           bigint NOT NULL DEFAULT 1,
  type_version       text,
  catalog_digest     text
);
CREATE INDEX idx_ontology_resource_object_type ON ontology_resource(object_type);

CREATE TABLE ontology_finding (
  id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  rule_id            text NOT NULL,
  resource_ref       text NOT NULL REFERENCES ontology_resource(id),
  severity           text NOT NULL,
  state              text NOT NULL,
  details            jsonb NOT NULL DEFAULT '{}'::jsonb,
  detected_at        timestamptz NOT NULL,
  resolved_at        timestamptz
);
CREATE INDEX idx_ontology_finding_rule_id ON ontology_finding(rule_id);
CREATE INDEX idx_ontology_finding_resource_ref ON ontology_finding(resource_ref);
CREATE INDEX idx_ontology_finding_state ON ontology_finding(state);

CREATE TABLE ontology_link (
  id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  link_type          text NOT NULL REFERENCES ontology_link_type(name),
  from_id            text NOT NULL,
  to_id              text NOT NULL,
  properties         jsonb NOT NULL DEFAULT '{}'::jsonb,
  created_at         timestamptz NOT NULL DEFAULT now(),
  type_version       text,
  catalog_digest     text
);
CREATE INDEX idx_ontology_link_from ON ontology_link(from_id);
CREATE INDEX idx_ontology_link_to ON ontology_link(to_id);

CREATE TABLE learned_action (             -- L2
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  rule_id            text NOT NULL,
  action_signature   text NOT NULL UNIQUE,
  action_payload     jsonb NOT NULL,
  success_count      integer NOT NULL DEFAULT 0,
  rollback_count     integer NOT NULL DEFAULT 0,
  last_used_at       timestamptz,
  created_at         timestamptz NOT NULL DEFAULT now(),
  catalog_version    text NOT NULL DEFAULT 'legacy',
  UNIQUE (catalog_version, action_signature)
);
CREATE INDEX idx_learned_action_rule_id ON learned_action(rule_id);
CREATE INDEX idx_learned_action_rule_catalog ON learned_action(rule_id, catalog_version);

CREATE TABLE ontology_embedding (         -- L3
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  resource_ref      text NOT NULL REFERENCES ontology_resource(id) ON DELETE CASCADE,
  model             text NOT NULL,
  embedding         vector(1536) NOT NULL,
  created_at        timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX idx_ontology_embedding_resource_ref ON ontology_embedding(resource_ref);
CREATE INDEX idx_ontology_embedding_hnsw
  ON ontology_embedding USING hnsw (embedding vector_cosine_ops);

CREATE TABLE t2_cache (                   -- L4
  id                uuid NOT NULL DEFAULT gen_random_uuid(),
  catalog_version   text NOT NULL,
  input_hash        text NOT NULL,
  output            jsonb NOT NULL,
  model             text NOT NULL,
  created_at        timestamptz NOT NULL DEFAULT now(),
  expires_at        timestamptz NOT NULL,
  PRIMARY KEY (catalog_version, id),
  UNIQUE (catalog_version, input_hash)
) PARTITION BY LIST (catalog_version);
CREATE INDEX idx_t2_cache_lookup
  ON t2_cache(catalog_version, input_hash, expires_at DESC, created_at DESC);
CREATE INDEX idx_t2_cache_expiry_cleanup
  ON t2_cache(expires_at, catalog_version, id);
```

### Cache capacity and maintenance

The lifecycle owns exact catalog partitions; the detached `t2_cache_legacy_default` remains
rollback material rather than a writable default partition. Each `(catalog_version, input_hash)`
has at most one result. Concurrent writes preserve the existing reader's winner ordering by expiry
and creation time instead of accumulating duplicate results.

Rotation physically removes at most 1,000 expired rows, including rows in active and registered rollback
catalogs, without deleting their bindings or immutable transition receipts. It considers at most
32 old partitions under one 15-second deadline. Row cleanup caps its cutoff at database time,
skips locked rows, and uses a narrow Core-only maintenance function rather than general DELETE
authority. Cleanup counts and the cutoff are bound to the rotation receipt; replaying the receipt
does not repeat maintenance.

For the first catalog, omit CLI `--rollback` only when the authoritative binding is `None`.
Once a rollback catalog exists, omission is rejected rather than inventing or ignoring that binding.

The migration deduplicates at most 10,000 rows atomically and fails with a maintenance requirement
if the backlog is larger. It does not discard detached legacy data or invent a rollback horizon.
See [database storage diagnostics](../../runbooks/database-storage-efficiency.md) before choosing
deployment-specific retention or legacy retirement.

Notes on the schema:

- `ontology_resource.properties` is stored **redacted**; the raw payload lives as a pointer in
  `audit_log` under the same identity and privacy rules as
  [security-and-identity.md § Data Protection](security-and-identity.md#data-protection).
- `t2_cache` is partitioned by `catalog_version`, and `expires_at` is the TTL read guard.
  A catalog promotion changes the version used by readers, so prior entries are not reused.
  `learned_action` rows are retained and selected with their catalog version for replay and
  audit history.
- UUID primary keys are generated by PostgreSQL. `action_signature` is unique within
  `catalog_version`, while `input_hash` and catalog digests provide stable correlation keys used
  for idempotent writes and replay.
- The bounded digest tombstone set refuses a new version when capacity is exhausted instead of
  forgetting an accepted identity.
- A service migration downgrade refuses to remove version-aware uniqueness while duplicate
  `action_signature` values span catalog versions. Resolve the collision first so rollback never
  silently drops a valid learned action.

## Boot and Reload

![Boot and Reload. The main stages are Git: catalog-as-code, process start, load ObjectType/LinkType/ActionType + Rule YAMLs, compile OPA/Rego, build in-memory dispatch indexes / applies_to, triggered_by inverted lookup, ready, PostgreSQL: instance state, Key Vault: resolved-models.json.](../../diagrams/generated/fdai-roadmap-architecture-rule-lookup-ontology-storage-01.en.svg)

- **Static artifacts source of truth is Git; instance state source of truth is PostgreSQL.**
  The two layers never overlap.
- A catalog PR merge -> `catalog_version` bump -> candidate dispatch indexes compile before
  publication. The current and N-1 indexes remain available for replay; a failed compilation
  leaves the prior current index untouched. New L2 readers scope by `catalog_version`, while
  L4 readers also require `expires_at > now()`, so old entries are not reused after promotion.
