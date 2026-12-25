-- Event log for the 15 agents (core-control-plane):
-- 1. agent_event: every event that an agent published, in order
-- 2. agent_event_delivery: one row for each agent that receives the event, written with the event
-- 3. agent_state: what an agent remembers between events
-- 4. agent_runtime: when each agent last ran, shared by all replicas
-- An agent handles an event and publishes its own events in one transaction, so a crash loses nothing.

CREATE TABLE IF NOT EXISTS agent_event (
    seq BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    event_id UUID NOT NULL DEFAULT gen_random_uuid(),
    topic TEXT NOT NULL,
    publisher TEXT NOT NULL,
    correlation_id TEXT NOT NULL,
    causation_seq BIGINT,
    hop SMALLINT NOT NULL DEFAULT 0,
    idempotency_key TEXT NOT NULL,
    ordering_key TEXT NOT NULL,
    payload JSONB NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
    emitted_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (topic, idempotency_key)
);

CREATE INDEX IF NOT EXISTS agent_event_correlation_idx ON agent_event (correlation_id, seq);
CREATE INDEX IF NOT EXISTS agent_event_emitted_idx ON agent_event (emitted_at);

CREATE TABLE IF NOT EXISTS agent_event_delivery (
    agent TEXT NOT NULL,
    seq BIGINT NOT NULL REFERENCES agent_event (seq) ON DELETE CASCADE,
    ordering_key TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'done', 'dead')),
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    last_error TEXT,
    completed_at TIMESTAMPTZ,
    PRIMARY KEY (agent, seq)
);

CREATE INDEX IF NOT EXISTS agent_event_delivery_pending_idx
    ON agent_event_delivery (seq, agent) WHERE state = 'pending';
CREATE INDEX IF NOT EXISTS agent_event_delivery_unfinished_idx
    ON agent_event_delivery (agent, ordering_key, seq) WHERE state <> 'done';
CREATE INDEX IF NOT EXISTS agent_event_delivery_seq_idx ON agent_event_delivery (seq);

CREATE TABLE IF NOT EXISTS agent_state (
    agent TEXT NOT NULL,
    key TEXT NOT NULL,
    value JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (agent, key)
);

CREATE TABLE IF NOT EXISTS agent_runtime (
    agent TEXT PRIMARY KEY,
    next_tick_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    last_seen_at TIMESTAMPTZ,
    last_event_at TIMESTAMPTZ,
    events_handled BIGINT NOT NULL DEFAULT 0,
    last_error TEXT,
    last_error_at TIMESTAMPTZ
);

-- The former message queue between agents. Its events are in the audit log, and Forseti judges
-- every open finding again, so the rows have no reader.
DELETE FROM action_outbox WHERE idempotency_key LIKE 'pantheon:%';

DO $$
BEGIN
    REVOKE ALL PRIVILEGES ON TABLE agent_event, agent_event_delivery, agent_state, agent_runtime
    FROM PUBLIC;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_core') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            agent_event, agent_event_delivery, agent_state, agent_runtime
        TO fdai_core;
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'fdai_operator') THEN
        GRANT SELECT ON TABLE agent_event, agent_event_delivery, agent_runtime TO fdai_operator;
    END IF;
END $$;
