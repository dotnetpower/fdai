-- What runs: the packages of each running image, virtual machine and web app, as one list per target.
-- A new vulnerability is compared with the stored lists at once, without reading anything again.
-- A target that could not be read keeps its row with the reason, so it never looks safe.
CREATE TABLE IF NOT EXISTS code_security_software_inventory (
    target TEXT PRIMARY KEY CHECK (char_length(target) BETWEEN 2 AND 1024),
    origin TEXT NOT NULL CHECK (origin IN ('registry', 'azure_inventory', 'in_guest', 'app_files')),
    repo_id TEXT NOT NULL DEFAULT 'container-image',
    -- Checked every day because a person asked for it once, also when nothing runs it.
    asked_for BOOLEAN NOT NULL DEFAULT FALSE,
    -- Names, versions and places. No file and no content of a file. Empty until the first reading.
    contents TEXT NOT NULL DEFAULT '',
    digest TEXT NOT NULL DEFAULT '',
    read_at TIMESTAMPTZ,
    tried_at TIMESTAMPTZ,
    failure TEXT NOT NULL DEFAULT '' CHECK (char_length(failure) <= 400),
    -- Which vulnerability lists the packages were compared with last.
    compared_with TEXT NOT NULL DEFAULT '',
    last_running_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_cs_software_digest
    ON code_security_software_inventory (digest) WHERE digest <> '';

-- Every running service that holds one vulnerability, without reading the full scan results.
CREATE INDEX IF NOT EXISTS idx_cs_sbom_vulnerability_ids
    ON code_security_sbom_component USING gin (vulnerability_ids jsonb_path_ops);
CREATE INDEX IF NOT EXISTS idx_cs_sbom_run
    ON code_security_sbom_component (run_id);
