-- Retain only the authenticated, installation-confidential carrier in the native Core store.
CREATE TABLE IF NOT EXISTS licensing_accepted_carrier (
    installation_binding TEXT NOT NULL CHECK (installation_binding ~ '^[0-9a-f]{64}$'),
    deployment_binding TEXT NOT NULL CHECK (deployment_binding ~ '^[0-9a-f]{64}$'),
    carrier TEXT NOT NULL CHECK (octet_length(carrier) BETWEEN 1 AND 16384),
    carrier_digest TEXT NOT NULL CHECK (carrier_digest ~ '^[0-9a-f]{64}$'),
    accepted_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (installation_binding, deployment_binding)
);
REVOKE ALL ON TABLE licensing_accepted_carrier FROM PUBLIC;
GRANT SELECT, INSERT ON TABLE licensing_accepted_carrier TO fdai_core;
