-- Migration Revision: 20261229_core_service_log
-- Down Revision: 20261227_core_agent_event_seal
-- Owner: core-control-plane
-- Extracted SQL Blocks: 4

-- Statement 1
-- What the services print while they run, for the operation log of the Console. The services remove
-- credentials and personal data before they write, and each one deletes its own old lines.
CREATE TABLE IF NOT EXISTS service_log (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    logged_at TIMESTAMPTZ NOT NULL,
    service TEXT NOT NULL,
    level TEXT NOT NULL CHECK (level IN ('info', 'warning', 'error')),
    area TEXT NOT NULL DEFAULT '',
    message TEXT NOT NULL,
    times INTEGER NOT NULL DEFAULT 1 CHECK (times > 0)
);

-- Statement 2
CREATE INDEX IF NOT EXISTS service_log_time_idx ON service_log (logged_at DESC, id DESC);

-- Statement 3
CREATE INDEX IF NOT EXISTS service_log_service_idx ON service_log (service, id DESC);

-- Statement 4
DO $$
BEGIN
    REVOKE ALL PRIVILEGES ON TABLE service_log FROM PUBLIC;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_core') THEN
        GRANT SELECT, INSERT, DELETE ON TABLE service_log TO fdai_core;
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_operator') THEN
        GRANT SELECT, INSERT, DELETE ON TABLE service_log TO fdai_operator;
    END IF;
END $$;
