-- Persistent Higher-Order Thought (HOT) Domain Calibration & Two-Phase Pre-Registration Schema
-- Ensures domain rolling Brier EMA, stagnation streaks, and pre-registered forecast tickets
-- survive restarts and settle strictly against independent external observations (self_reward = 0.0).

CREATE TABLE IF NOT EXISTS hot_domain_calibration_state (
    domain_slug TEXT PRIMARY KEY CHECK (domain_slug ~ '^[A-Za-z0-9_.:-]{1,128}$'),
    rolling_brier_ema DOUBLE PRECISION NOT NULL DEFAULT 0.12 CHECK (rolling_brier_ema = rolling_brier_ema AND rolling_brier_ema >= 0.0 AND rolling_brier_ema <= 1.0),
    last_calibration_drift DOUBLE PRECISION NOT NULL DEFAULT 0.0 CHECK (last_calibration_drift = last_calibration_drift AND last_calibration_drift >= 0.0 AND last_calibration_drift <= 1.0),
    total_settlements BIGINT NOT NULL DEFAULT 0 CHECK (total_settlements >= 0),
    total_hot_vetoes BIGINT NOT NULL DEFAULT 0 CHECK (total_hot_vetoes >= 0),
    zero_gain_streak INTEGER NOT NULL DEFAULT 0 CHECK (zero_gain_streak >= 0 AND zero_gain_streak <= 64),
    blind_repeat_streak INTEGER NOT NULL DEFAULT 0 CHECK (blind_repeat_streak >= 0 AND blind_repeat_streak <= 64),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS hot_forecast_ticket (
    ticket_id BIGINT PRIMARY KEY CHECK (ticket_id >= 1),
    domain_slug TEXT NOT NULL CHECK (domain_slug ~ '^[A-Za-z0-9_.:-]{1,128}$'),
    target_scope TEXT NOT NULL CHECK (char_length(target_scope) BETWEEN 1 AND 512),
    action_type_id TEXT NOT NULL CHECK (char_length(action_type_id) BETWEEN 1 AND 128),
    pre_registered_s1_conf DOUBLE PRECISION NOT NULL CHECK (pre_registered_s1_conf = pre_registered_s1_conf AND pre_registered_s1_conf >= 0.0 AND pre_registered_s1_conf <= 1.0),
    predicted_rel_gain DOUBLE PRECISION NOT NULL CHECK (predicted_rel_gain = predicted_rel_gain AND predicted_rel_gain >= 0.0 AND predicted_rel_gain <= 1.0),
    predicted_outcome DOUBLE PRECISION NOT NULL CHECK (predicted_outcome = predicted_outcome),
    conformal_lower DOUBLE PRECISION NOT NULL CHECK (conformal_lower = conformal_lower),
    conformal_upper DOUBLE PRECISION NOT NULL CHECK (conformal_upper = conformal_upper AND conformal_upper >= conformal_lower),
    registered_unix_ms BIGINT NOT NULL CHECK (registered_unix_ms >= 0),
    ttl_ms BIGINT NOT NULL DEFAULT 1800000 CHECK (ttl_ms >= 1000),
    settlement_status TEXT NOT NULL DEFAULT 'open' CHECK (settlement_status IN ('open', 'settled', 'vetoed', 'expired')),
    observed_outcome DOUBLE PRECISION NULL CHECK (observed_outcome IS NULL OR observed_outcome = observed_outcome),
    brier_error DOUBLE PRECISION NULL CHECK (brier_error IS NULL OR (brier_error = brier_error AND brier_error >= 0.0 AND brier_error <= 1.0)),
    settled_at TIMESTAMPTZ NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_hot_forecast_ticket_open_domain
    ON hot_forecast_ticket (domain_slug, settlement_status, registered_unix_ms DESC);
