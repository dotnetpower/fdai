-- Thor reads the Core-resolved ceiling but never receives entitlement payloads.
GRANT SELECT (singleton, notice, observed_at, trial_expires_at)
    ON TABLE licensing_entitlement_state TO fdai_executor;
