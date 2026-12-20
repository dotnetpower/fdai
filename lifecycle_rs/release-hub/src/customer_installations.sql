CREATE TABLE IF NOT EXISTS fdai_release_installation_serials (
    installation_id text PRIMARY KEY,
    customer_name text NOT NULL,
    label text NOT NULL,
    serial_digest text NOT NULL UNIQUE,
    serial_suffix text NOT NULL,
    issued_by uuid NOT NULL,
    issued_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    expires_at timestamptz NOT NULL DEFAULT (statement_timestamp() + interval '1 day'),
    claimed_at timestamptz,
    credential_digest text UNIQUE,
    tenant_id uuid,
    subscription_id uuid,
    revoked_at timestamptz,
    revoked_by uuid,
    CHECK ((claimed_at IS NULL) = (credential_digest IS NULL)),
    CHECK ((claimed_at IS NULL) = (tenant_id IS NULL)),
    CHECK ((claimed_at IS NULL) = (subscription_id IS NULL))
);

CREATE TABLE IF NOT EXISTS fdai_release_installation_observations (
    installation_id text NOT NULL REFERENCES fdai_release_installation_serials,
    release_version text NOT NULL,
    image_digest text NOT NULL,
    observed_at timestamptz NOT NULL,
    received_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (installation_id, observed_at)
);

CREATE TABLE IF NOT EXISTS fdai_release_installation_claim_budget (
    minute timestamptz PRIMARY KEY,
    requests integer NOT NULL CHECK (requests BETWEEN 1 AND 60)
);

CREATE TABLE IF NOT EXISTS fdai_release_entitlement_recipients (
    installation_id text PRIMARY KEY REFERENCES fdai_release_installation_serials,
    installation_binding text NOT NULL,
    deployment_binding text NOT NULL,
    fingerprint text NOT NULL,
    public_key text NOT NULL
);

CREATE TABLE IF NOT EXISTS fdai_release_entitlement_carriers (
    installation_id text PRIMARY KEY REFERENCES fdai_release_entitlement_recipients,
    carrier text NOT NULL CHECK (octet_length(carrier) BETWEEN 1 AND 16384),
    carrier_digest text NOT NULL,
    staged_by uuid NOT NULL,
    staged_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    reserved_at timestamptz
);
ALTER TABLE fdai_release_entitlement_carriers ADD COLUMN IF NOT EXISTS reserved_at timestamptz;
