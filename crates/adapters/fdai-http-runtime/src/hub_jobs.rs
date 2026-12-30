// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One-shot commands that the Hub's manual Container Apps Jobs run.
//!
//! `migrate` creates the Hub's own tables. `bootstrap` prepares a new PostgreSQL server: it binds
//! the Hub's managed identity to a database role and writes the first Key Vault secrets. Both can
//! run again; existing roles and secrets are kept, and a conflict stops the command.

use crate::hub_pg_auth::POSTGRES_RESOURCE;
use crate::hub_security::HubPgLedger;
use base64::Engine as _;
use fdai_adapter_cloud::KeylessAzureAdapter;
use fdai_adapter_postgres::{pg_quote_literal, PgConnectionConfig, PgSslMode, PgWireClient};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::body::Bytes;
use hyper::{header, Method, Request, StatusCode};
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use zeroize::Zeroizing;

const ENV_BOOTSTRAP_CONFIG: &str = "FDAI_HUB_BOOTSTRAP_CONFIG";
const MAX_CONFIG_BYTES: usize = 16_384;
const VAULT_RESOURCE: &str = "https://vault.azure.net";
const VAULT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_VAULT_RESPONSE_BYTES: usize = 64 * 1024;
const DATABASE_SECRET: &str = "hub-database-url";
const SIGNING_SECRET: &str = "development-signing-key";
/// The fixed DER header of an Ed25519 PKCS#8 v1 private key; the 32-byte seed follows it.
const PKCS8_V1_ED25519: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

type JobResult<T> = Result<T, &'static str>;

/// Where the Hub keeps its state, as `migrate` found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubMigration {
    Database,
    File,
}

/// Creates the Hub's own tables. A Hub with a state file has no schema, so there is nothing to do.
pub async fn run_hub_migration(service_id: &str) -> Result<HubMigration, String> {
    let state_path = match service_id {
        "release-hub" => "FDAI_RELEASE_HUB_STATE_PATH",
        _ => "FDAI_LIFECYCLE_HUB_STATE_PATH",
    };
    let Some(ledger) = HubPgLedger::try_from_env(service_id)? else {
        // Without either setting the Job is misconfigured, and success would hide that.
        return if std::env::var(state_path).is_ok_and(|path| !path.trim().is_empty()) {
            Ok(HubMigration::File)
        } else {
            Err(format!("neither a Hub database URL nor {state_path} is configured"))
        };
    };
    ledger.ensure_schema().await?;
    ledger.load_state_with_revision().await?;
    Ok(HubMigration::Database)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BootstrapConfig {
    database_host: String,
    database_name: String,
    runtime_name: String,
    runtime_object_id: String,
    bootstrap_name: String,
    bootstrap_client_id: String,
    vault_uri: String,
}

fn is_identifier(name: &str) -> bool {
    name.len() <= 63
        && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn is_uuid(raw: &str) -> bool {
    raw.len() == 36
        && raw.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Accepts exactly one lower-case DNS label between `prefix` and `suffix`.
fn is_azure_host(raw: &str, prefix: &str, suffix: &str) -> bool {
    raw.strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(suffix))
        .is_some_and(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

impl BootstrapConfig {
    fn parse(raw: &str) -> JobResult<Self> {
        if raw.len() > MAX_CONFIG_BYTES {
            return Err("configuration-too-large");
        }
        let config: Self = serde_json::from_str(raw).map_err(|_| "configuration-invalid")?;
        if !is_azure_host(&config.database_host, "", ".postgres.database.azure.com") {
            return Err("configuration-database-host");
        }
        if !is_azure_host(&config.vault_uri, "https://", ".vault.azure.net/") {
            return Err("configuration-vault");
        }
        if ![&config.runtime_name, &config.bootstrap_name, &config.database_name]
            .into_iter()
            .all(|name| is_identifier(name))
        {
            return Err("configuration-name");
        }
        if !is_uuid(&config.runtime_object_id) || !is_uuid(&config.bootstrap_client_id) {
            return Err("configuration-identity");
        }
        if config.runtime_name == config.bootstrap_name {
            return Err("configuration-identities-not-distinct");
        }
        Ok(config)
    }

    /// The runtime's passwordless URL. A stored secret must match it byte for byte, so the format
    /// stays the one that earlier installations already hold.
    fn database_url(&self) -> String {
        format!(
            "postgresql+psycopg://{}@{}/{}?sslmode=verify-full&sslrootcert=%2Fetc%2Fssl%2Fcerts%2Fca-certificates.crt",
            self.runtime_name, self.database_host, self.database_name
        )
    }
}

/// Returns the object IDs that Azure has bound to `role`.
fn principal_object_ids(rows: &[Vec<Option<String>>], role: &str) -> JobResult<Vec<String>> {
    let mut ids = Vec::new();
    for row in rows {
        let record: serde_json::Map<String, Value> = row
            .first()
            .and_then(Option::as_deref)
            .and_then(|raw| serde_json::from_str(raw).ok())
            .ok_or("principal-catalog-record")?;
        let field = |name: &str| {
            record
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .and_then(|(_, value)| value.as_str())
        };
        let found = field("rolename")
            .or_else(|| field("rolname"))
            .ok_or("principal-catalog-schema")?;
        if found == role {
            let id = field("objectid")
                .filter(|id| is_uuid(id))
                .ok_or("principal-object-id")?;
            ids.push(id.to_ascii_lowercase());
        }
    }
    Ok(ids)
}

async fn bound_principals(client: &mut PgWireClient, role: &str) -> JobResult<Vec<String>> {
    let listed = client
        .simple_query(
            "SELECT to_jsonb(principal)::text FROM pg_catalog.pgaadauth_list_principals(false) AS principal",
        )
        .await
        .map_err(|_| "principal-list")?;
    principal_object_ids(&listed.rows, role)
}

/// Binds the runtime identity to its role, or confirms the binding that is already there.
async fn ensure_principal(client: &mut PgWireClient, config: &BootstrapConfig) -> JobResult<()> {
    let expected = [config.runtime_object_id.to_ascii_lowercase()];
    let current = bound_principals(client, &config.runtime_name).await?;
    if !current.is_empty() {
        return if current == expected { Ok(()) } else { Err("principal-conflict") };
    }
    let role = pg_quote_literal(&config.runtime_name);
    let unbound = client
        .simple_query(&format!("SELECT 1 FROM pg_roles WHERE rolname = {role}"))
        .await
        .map_err(|_| "principal-role-read")?;
    if !unbound.rows.is_empty() {
        return Err("principal-unbound-role");
    }
    client
        .simple_query(&format!(
            "SELECT * FROM pg_catalog.pgaadauth_create_principal_with_oid({role}, {}, 'service', false, false)",
            pg_quote_literal(&config.runtime_object_id)
        ))
        .await
        .map_err(|_| "principal-create")?;
    if bound_principals(client, &config.runtime_name).await? == expected {
        Ok(())
    } else {
        Err("principal-readback")
    }
}

struct Vault {
    base: String,
    token: Zeroizing<String>,
    client: hyper_util::client::legacy::Client<crate::ServiceHttpConnector, Full<Bytes>>,
}

struct StoredSecret {
    value: Zeroizing<String>,
    id: String,
}

impl Vault {
    fn new(base: &str, token: String) -> Self {
        Self {
            base: base.to_string(),
            token: Zeroizing::new(token),
            client: crate::build_service_http_client(
                Duration::from_secs(5),
                1,
                Duration::from_secs(30),
            ),
        }
    }

    async fn send(&self, method: Method, name: &str, body: Bytes) -> JobResult<(StatusCode, Bytes)> {
        let request = Request::builder()
            .method(method)
            .uri(format!("{}secrets/{name}?api-version=7.4", self.base))
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token.as_str()))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Full::new(body))
            .map_err(|_| "vault-request")?;
        tokio::time::timeout(VAULT_TIMEOUT, async {
            let response = self.client.request(request).await.map_err(|_| "vault-unreachable")?;
            let status = response.status();
            let body = Limited::new(response.into_body(), MAX_VAULT_RESPONSE_BYTES)
                .collect()
                .await
                .map_err(|_| "vault-response")?
                .to_bytes();
            Ok((status, body))
        })
        .await
        .map_err(|_| "vault-timeout")?
    }

    async fn read(&self, name: &str) -> JobResult<Option<StoredSecret>> {
        let (status, body) = self.send(Method::GET, name, Bytes::new()).await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if status != StatusCode::OK {
            return Err("vault-secret-read");
        }
        let record: Value = serde_json::from_slice(&body).map_err(|_| "vault-secret-record")?;
        if record["attributes"]["enabled"] != json!(true) {
            return Err("vault-secret-disabled");
        }
        let value = record["value"].as_str().ok_or("vault-secret-value")?;
        let id = record["id"]
            .as_str()
            .filter(|id| {
                id.rsplit_once('/').is_some_and(|(path, version)| {
                    path.ends_with(&format!("/secrets/{name}"))
                        && version.len() == 32
                        && version.bytes().all(|b| b.is_ascii_hexdigit())
                })
            })
            .ok_or("vault-secret-version-record")?;
        Ok(Some(StoredSecret {
            value: Zeroizing::new(value.to_string()),
            id: id.to_string(),
        }))
    }

    /// Writes `value` and reads it back, so the reported version is the one that holds it.
    async fn create(&self, name: &str, value: &str) -> JobResult<StoredSecret> {
        let body = json!({"value": value, "attributes": {"enabled": true}}).to_string();
        let (status, _) = self.send(Method::PUT, name, Bytes::from(body)).await?;
        if status != StatusCode::OK {
            return Err("vault-secret-create");
        }
        self.read(name)
            .await?
            .filter(|stored| stored.value.as_str() == value)
            .ok_or("vault-secret-conflict")
    }

    /// Keeps a matching secret, creates a missing one, and never replaces a different one.
    async fn ensure_database_url(&self, url: &str) -> JobResult<StoredSecret> {
        match self.read(DATABASE_SECRET).await? {
            Some(stored) if stored.value.as_str() == url => Ok(stored),
            Some(_) => Err("vault-secret-conflict"),
            None => self.create(DATABASE_SECRET, url).await,
        }
    }

    async fn ensure_signing_key(&self) -> JobResult<StoredSecret> {
        match self.read(SIGNING_SECRET).await? {
            Some(stored) if is_ed25519_pem(&stored.value) => Ok(stored),
            Some(_) => Err("signing-key-type"),
            None => self.create(SIGNING_SECRET, &new_ed25519_pem()?).await,
        }
    }
}

fn new_ed25519_pem() -> JobResult<Zeroizing<String>> {
    let mut der = Zeroizing::new([0_u8; 48]);
    der[..16].copy_from_slice(&PKCS8_V1_ED25519);
    SystemRandom::new()
        .fill(&mut der[16..])
        .map_err(|_| "signing-key-generate")?;
    Ok(Zeroizing::new(format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        base64::engine::general_purpose::STANDARD.encode(der.as_slice())
    )))
}

fn is_ed25519_pem(raw: &str) -> bool {
    let body: String = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("-----"))
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .is_ok_and(|der| ring::signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der).is_ok())
}

/// Prepares the database role, its grants and the secrets. `server` signs in as the temporary
/// administrator. The session lock on `postgres` covers every step, so two runs cannot interleave.
async fn initialize(
    config: &BootstrapConfig,
    server: &PgConnectionConfig,
    vault: &Vault,
) -> JobResult<[StoredSecret; 2]> {
    let mut admin = PgWireClient::connect(server).await.map_err(|_| "database-connect")?;
    admin
        .simple_query("SELECT pg_advisory_lock(hashtext('fdai_hub_bootstrap'))")
        .await
        .map_err(|_| "database-lock")?;
    ensure_principal(&mut admin, config).await?;
    let product = PgConnectionConfig {
        database: config.database_name.clone(),
        ..server.clone()
    };
    // Both names passed `is_identifier`, so quoting them is safe.
    let (database, role) = (&config.database_name, &config.runtime_name);
    let mut grants = PgWireClient::connect(&product).await.map_err(|_| "product-database-connect")?;
    grants
        .simple_query(&format!(
            "BEGIN; GRANT CONNECT ON DATABASE \"{database}\" TO \"{role}\"; GRANT USAGE, CREATE ON SCHEMA public TO \"{role}\";"
        ))
        .await
        .map_err(|_| "product-database-grant")?;
    // The grants commit only after the secrets exist. An early return drops the connection, and
    // PostgreSQL then rolls the grants back.
    let secrets = [
        vault.ensure_database_url(&config.database_url()).await?,
        vault.ensure_signing_key().await?,
    ];
    grants.simple_query("COMMIT").await.map_err(|_| "product-database-commit")?;
    let _ = grants.terminate().await;
    let _ = admin.terminate().await;
    Ok(secrets)
}

/// Runs the first-time setup from `FDAI_HUB_BOOTSTRAP_CONFIG`. Prints secret version IDs, never values.
pub async fn run_hub_bootstrap() -> Result<(), &'static str> {
    let raw = std::env::var(ENV_BOOTSTRAP_CONFIG).map_err(|_| "configuration-missing")?;
    let config = BootstrapConfig::parse(&raw)?;
    let identity = KeylessAzureAdapter::try_new(None).map_err(|_| "identity")?;
    let client_id = config.bootstrap_client_id.as_str();
    let password = identity
        .acquire_bearer_token_for_uami(POSTGRES_RESOURCE, client_id, None)
        .await
        .map_err(|_| "database-token")?;
    let vault_token = identity
        .acquire_bearer_token_for_uami(VAULT_RESOURCE, client_id, None)
        .await
        .map_err(|_| "vault-token")?;
    let server = PgConnectionConfig {
        host: config.database_host.clone(),
        port: 5432,
        user: config.bootstrap_name.clone(),
        password,
        database: String::from("postgres"),
        ssl_mode: PgSslMode::VerifyFull,
        ssl_root_cert: None,
        options: Some(String::from(
            "-c statement_timeout=10000 -c lock_timeout=5000 -c idle_in_transaction_session_timeout=60000",
        )),
    };
    let secrets = initialize(&config, &server, &Vault::new(&config.vault_uri, vault_token)).await?;
    for (name, secret) in [DATABASE_SECRET, SIGNING_SECRET].into_iter().zip(&secrets) {
        println!("hub_bootstrap_secret_version name={name} id={}", secret.id);
    }
    Ok(())
}

#[cfg(test)]
#[path = "hub_jobs_tests.rs"]
mod tests;
