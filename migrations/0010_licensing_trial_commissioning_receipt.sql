-- The original commissioning receipt survives a missing Trial row and cannot open a new window.
CREATE TABLE IF NOT EXISTS licensing_trial_commissioning_receipt (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    installation_binding TEXT NOT NULL CHECK (installation_binding ~ '^[0-9a-f]{64}$'),
    deployment_binding TEXT NOT NULL CHECK (deployment_binding ~ '^[0-9a-f]{64}$'),
    original_activated_at TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ NOT NULL
);
REVOKE ALL ON TABLE licensing_trial_commissioning_receipt FROM PUBLIC;
GRANT SELECT, INSERT ON TABLE licensing_trial_commissioning_receipt TO fdai_core;
