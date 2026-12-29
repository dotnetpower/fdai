-- Migration Revision: 20261229_core_scale_indexes
-- Down Revision: 20261229_core_service_log
-- Owner: core-control-plane
-- Extracted SQL Blocks: 36

-- Indexes for installations with dozens of subscriptions, where the screens and the agents read these
-- tables from end to end. Every index is built without blocking writers. An interrupted build leaves an
-- unusable index behind, so each one is removed first and the file can run again.

-- Statement 1
DROP INDEX CONCURRENTLY IF EXISTS audit_log_created_idx;

-- Statement 2
CREATE INDEX CONCURRENTLY audit_log_created_idx ON audit_log (created_at) INCLUDE (seq, action_kind, mode, actor);

-- Statement 3
DROP INDEX CONCURRENTLY IF EXISTS audit_log_action_kind_idx;

-- Statement 4
CREATE INDEX CONCURRENTLY audit_log_action_kind_idx ON audit_log (action_kind text_pattern_ops, seq DESC);

-- Statement 5
DROP INDEX CONCURRENTLY IF EXISTS inventory_observation_journal_effective_idx;

-- Statement 6
CREATE INDEX CONCURRENTLY inventory_observation_journal_effective_idx ON inventory_observation_journal (effective_at) INCLUDE (watermark, source_identity, operation, projection_mode);

-- Statement 7
DROP INDEX CONCURRENTLY IF EXISTS inventory_observation_journal_observed_idx;

-- Statement 8
CREATE INDEX CONCURRENTLY inventory_observation_journal_observed_idx ON inventory_observation_journal (observed_at);

-- Statement 9
DROP INDEX CONCURRENTLY IF EXISTS inventory_observation_journal_recorded_idx;

-- Statement 10
CREATE INDEX CONCURRENTLY inventory_observation_journal_recorded_idx ON inventory_observation_journal (recorded_at);

-- Statement 11
DROP INDEX CONCURRENTLY IF EXISTS ontology_resource_updated_idx;

-- Statement 12
CREATE INDEX CONCURRENTLY ontology_resource_updated_idx ON ontology_resource (updated_at, object_type) INCLUDE (revision);

-- Statement 13
DROP INDEX CONCURRENTLY IF EXISTS ontology_resource_lower_id_idx;

-- Statement 14
CREATE INDEX CONCURRENTLY ontology_resource_lower_id_idx ON ontology_resource (lower(id)) WHERE object_type <> 'Change';

-- Statement 15
DROP INDEX CONCURRENTLY IF EXISTS ontology_resource_change_time_idx;

-- Statement 16
CREATE INDEX CONCURRENTLY ontology_resource_change_time_idx ON ontology_resource ((COALESCE(properties->>'effective_at', ''))) WHERE object_type = 'Change' AND COALESCE(properties->>'change_type', '') <> '';

-- Statement 17
DROP INDEX CONCURRENTLY IF EXISTS ontology_finding_open_resource_idx;

-- Statement 18
CREATE INDEX CONCURRENTLY ontology_finding_open_resource_idx ON ontology_finding (lower(resource_ref)) WHERE state = 'open';

-- Statement 19
DROP INDEX CONCURRENTLY IF EXISTS agent_event_delivery_done_idx;

-- Statement 20
CREATE INDEX CONCURRENTLY agent_event_delivery_done_idx ON agent_event_delivery (completed_at) INCLUDE (agent) WHERE state = 'done';

-- Statement 21
DROP INDEX CONCURRENTLY IF EXISTS agent_event_sample_idx;

-- Statement 22
CREATE INDEX CONCURRENTLY agent_event_sample_idx ON agent_event (emitted_at) WHERE payload->>'kind' LIKE 'sample.%';

-- Statement 23
DROP INDEX CONCURRENTLY IF EXISTS azure_telemetry_series_time_idx;

-- Statement 24
-- Small: it only stores the time range of every group of table pages.
CREATE INDEX CONCURRENTLY azure_telemetry_series_time_idx ON azure_telemetry_series USING brin (valid_at) WITH (pages_per_range = 32, autosummarize = on);

-- Statement 25
DROP INDEX CONCURRENTLY IF EXISTS ontology_resource_type_idx;

-- Statement 26
CREATE INDEX CONCURRENTLY ontology_resource_type_idx ON ontology_resource ((properties->>'type'), id) WHERE object_type = 'Resource';

-- Statement 27
-- PostgreSQL waits by default until a fifth of a table changed before it cleans up or counts again. In a
-- table of millions of rows that is days of dead rows and old statistics.
ALTER TABLE azure_telemetry_series SET (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.02, autovacuum_vacuum_insert_scale_factor = 0.05);

-- Statement 28
ALTER TABLE audit_log SET (autovacuum_vacuum_insert_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.02);

-- Statement 29
ALTER TABLE agent_event_delivery SET (autovacuum_vacuum_scale_factor = 0.02, autovacuum_analyze_scale_factor = 0.02, autovacuum_vacuum_insert_scale_factor = 0.05);

-- Statement 30
DROP INDEX CONCURRENTLY IF EXISTS agent_event_copy_idx;

-- Statement 31
-- Events that only repeat what the audit log or the ontology keeps. They leave the event log early.
CREATE INDEX CONCURRENTLY agent_event_copy_idx ON agent_event (emitted_at) WHERE topic = 'object.audit-entry' OR payload->>'kind' = 'change.delta';

-- Statement 32
-- Half of the space of the two metric tables was the same long resource id in two indexes. The unique
-- index of the points also answers "newest first", because PostgreSQL reads it from its end.
DROP INDEX CONCURRENTLY IF EXISTS idx_azure_telemetry_resource_concept_time;

-- Statement 33
DROP INDEX CONCURRENTLY IF EXISTS azure_telemetry_rollup_point_idx;

-- Statement 34
CREATE UNIQUE INDEX CONCURRENTLY azure_telemetry_rollup_point_idx ON azure_telemetry_rollup_hourly (resource_id, metric_or_change_concept, bucket_hour, subscription_id);

-- Statement 35
ALTER TABLE azure_telemetry_rollup_hourly DROP CONSTRAINT IF EXISTS azure_telemetry_rollup_hourly_pkey;

-- Statement 36
DROP INDEX CONCURRENTLY IF EXISTS idx_azure_telemetry_rollup_warm_lookup;
