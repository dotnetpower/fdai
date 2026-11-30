-- Off-Path Autonomous Pantheon Deliberation & Structured @Mention Storage
-- Read-only advisory deliberation records with Saga SHA-256 transcript seals.
-- Never grants execution authority and never auto-mutates Azure resources.

CREATE TABLE IF NOT EXISTS agent_deliberation_session (
    id TEXT PRIMARY KEY CHECK (char_length(id) BETWEEN 4 AND 128),
    dedup_key TEXT NOT NULL CHECK (char_length(dedup_key) BETWEEN 1 AND 256),
    cadence TEXT NOT NULL CHECK (
        cadence IN ('morning', 'weekly', 'monthly', 'situational', 'manual', 'calibration')
    ),
    category TEXT NOT NULL CHECK (
        category IN ('security', 'resilience', 'cost', 'distillation', 'improvement')
    ),
    trigger_kind TEXT NOT NULL CHECK (
        trigger_kind IN (
            'scheduled',
            'situational_unanswered_alert',
            'situational_exposure',
            'situational_hil_expiring',
            'manual',
            'calibration'
        )
    ),
    status TEXT NOT NULL CHECK (
        status IN ('running', 'completed', 'partial', 'held', 'aborted')
    ),
    consensus_state TEXT NOT NULL CHECK (
        consensus_state IN ('aligned', 'conflicting', 'insufficient_evidence')
    ),
    title_ko TEXT NOT NULL,
    title_en TEXT NOT NULL,
    summary_ko TEXT NOT NULL DEFAULT '',
    summary_en TEXT NOT NULL DEFAULT '',
    scope_ref TEXT NOT NULL DEFAULT '',
    moderator_agent TEXT NOT NULL DEFAULT 'Odin' CHECK (moderator_agent = 'Odin'),
    participants JSONB NOT NULL DEFAULT '[]'::jsonb,
    mentioned_agents JSONB NOT NULL DEFAULT '[]'::jsonb,
    artifacts JSONB NOT NULL DEFAULT '[]'::jsonb,
    evidence_refs JSONB NOT NULL DEFAULT '[]'::jsonb,
    round_count INT NOT NULL DEFAULT 0 CHECK (round_count >= 0),
    mention_count INT NOT NULL DEFAULT 0 CHECK (mention_count >= 0),
    prompt_tokens BIGINT NOT NULL DEFAULT 0 CHECK (prompt_tokens >= 0),
    completion_tokens BIGINT NOT NULL DEFAULT 0 CHECK (completion_tokens >= 0),
    total_tokens BIGINT NOT NULL DEFAULT 0 CHECK (total_tokens >= 0),
    cost_microusd BIGINT NOT NULL DEFAULT 0 CHECK (cost_microusd >= 0),
    duration_ms BIGINT NOT NULL DEFAULT 0 CHECK (duration_ms >= 0),
    model_used TEXT NOT NULL DEFAULT '',
    transcript_sha256 TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    completed_at TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_agent_delib_session_created
    ON agent_deliberation_session (created_at DESC);

CREATE INDEX IF NOT EXISTS idx_agent_delib_session_cat_cadence
    ON agent_deliberation_session (category, cadence, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_agent_delib_session_dedup
    ON agent_deliberation_session (dedup_key, created_at DESC);

CREATE TABLE IF NOT EXISTS agent_deliberation_turn (
    session_id TEXT NOT NULL REFERENCES agent_deliberation_session(id) ON DELETE CASCADE,
    turn_index INT NOT NULL CHECK (turn_index >= 0),
    round_no INT NOT NULL DEFAULT 1 CHECK (round_no >= 1),
    speaker_agent TEXT NOT NULL CHECK (
        speaker_agent IN (
            'Odin', 'Thor', 'Forseti', 'Huginn', 'Heimdall',
            'Vidar', 'Var', 'Bragi', 'Saga', 'Mimir',
            'Muninn', 'Norns', 'Njord', 'Freyr', 'Loki'
        )
    ),
    turn_kind TEXT NOT NULL CHECK (
        turn_kind IN (
            'opening',
            'position',
            'critique',
            'mention_request',
            'mention_response',
            'summary'
        )
    ),
    reply_to_turn INT,
    mentioned_agent TEXT NOT NULL DEFAULT '',
    mention_intent TEXT NOT NULL DEFAULT '',
    body_ko TEXT NOT NULL,
    body_en TEXT NOT NULL,
    evidence_refs JSONB NOT NULL DEFAULT '[]'::jsonb,
    fact_snapshot JSONB NOT NULL DEFAULT '{}'::jsonb,
    prompt_tokens BIGINT NOT NULL DEFAULT 0 CHECK (prompt_tokens >= 0),
    completion_tokens BIGINT NOT NULL DEFAULT 0 CHECK (completion_tokens >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (session_id, turn_index)
);

CREATE INDEX IF NOT EXISTS idx_agent_delib_turn_speaker
    ON agent_deliberation_turn (speaker_agent, created_at DESC);
