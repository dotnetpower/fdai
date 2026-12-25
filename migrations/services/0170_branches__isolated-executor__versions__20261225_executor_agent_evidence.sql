-- Migration Revision: executor_agent_evidence_20261225
-- Down Revision: executor_human_access_read_20260915
-- Owner: isolated-executor
-- Extracted SQL Blocks: 1

-- Statement 1
-- The executor compares each change with what the agents published, finds the resource in the
-- inventory, and writes its own audit. Its restricted role had none of these rights.
UPDATE state_kv SET key = substr(key, 9), updated_at = clock_timestamp()
WHERE starts_with(key, 'runtime:isolated-executor:')
  AND NOT EXISTS (SELECT 1 FROM state_kv known WHERE known.key = substr(state_kv.key, 9));

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_executor') THEN
        GRANT SELECT ON TABLE agent_event, ontology_resource, python_task_artifact TO fdai_executor;
        GRANT SELECT, INSERT ON TABLE executor_audit_intent, executor_audit_closure TO fdai_executor;
        GRANT SELECT, INSERT, UPDATE ON TABLE executor_idempotency_reservation TO fdai_executor;
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_core') THEN
        GRANT SELECT, INSERT ON TABLE python_task_artifact TO fdai_core;
    END IF;
END $$;
