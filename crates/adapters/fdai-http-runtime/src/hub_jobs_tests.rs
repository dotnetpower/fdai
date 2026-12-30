// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use axum::extract::{Path, State};
use axum::response::IntoResponse as _;
use axum::{routing::get, Json, Router};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Secrets = Arc<Mutex<BTreeMap<String, String>>>;

const RUNTIME_ID: &str = "11111111-2222-3333-4444-555555555555";

fn raw_config() -> Value {
    json!({
        "database_host": "pg-example.postgres.database.azure.com",
        "database_name": "release_hub",
        "runtime_name": "id-example-release",
        "runtime_object_id": RUNTIME_ID,
        "bootstrap_name": "id-example-release-bootstrap",
        "bootstrap_client_id": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        "vault_uri": "https://kv-example.vault.azure.net/",
    })
}

/// A Key Vault stand-in that stores secrets in memory and checks the bearer token.
async fn fake_vault(secrets: Secrets) -> Result<Vault, std::io::Error> {
    fn record(name: &str, value: &str) -> Value {
        json!({
            "value": value,
            "id": format!("https://kv-example.vault.azure.net/secrets/{name}/{}", "a".repeat(32)),
            "attributes": {"enabled": true},
        })
    }
    let app = Router::new()
        .route(
            "/secrets/{name}",
            get(
                |State(s): State<Secrets>, Path(name): Path<String>, headers: axum::http::HeaderMap| async move {
                    if headers.get("authorization").is_none_or(|v| v != "Bearer vault-token") {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                    match s.lock().unwrap_or_else(PoisonError::into_inner).get(&name) {
                        Some(value) => Json(record(&name, value)).into_response(),
                        None => StatusCode::NOT_FOUND.into_response(),
                    }
                },
            )
            .put(
                |State(s): State<Secrets>, Path(name): Path<String>, Json(body): Json<Value>| async move {
                    let value = body["value"].as_str().unwrap_or_default().to_string();
                    let reply = record(&name, &value);
                    s.lock().unwrap_or_else(PoisonError::into_inner).insert(name, value);
                    Json(reply)
                },
            ),
        )
        .with_state(secrets);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}/", listener.local_addr()?);
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(Vault::new(&base, String::from("vault-token")))
}

#[test]
fn configuration_is_bounded_to_azure_hosts_and_distinct_identities() {
    assert!(BootstrapConfig::parse(&raw_config().to_string()).is_ok());
    for (field, value, reason) in [
        ("database_host", "pg.example.com", "configuration-database-host"),
        ("database_host", "a.b.postgres.database.azure.com", "configuration-database-host"),
        ("vault_uri", "http://kv-example.vault.azure.net/", "configuration-vault"),
        ("vault_uri", "https://evil.example/x.vault.azure.net/", "configuration-vault"),
        ("runtime_name", "id\"; DROP ROLE x; --", "configuration-name"),
        ("database_name", "", "configuration-name"),
        ("runtime_object_id", "not-a-uuid", "configuration-identity"),
        ("runtime_name", "id-example-release-bootstrap", "configuration-identities-not-distinct"),
        ("unexpected", "x", "configuration-invalid"),
    ] {
        let mut raw = raw_config();
        raw[field] = json!(value);
        assert_eq!(
            BootstrapConfig::parse(&raw.to_string()).err(),
            Some(reason),
            "{field}={value}"
        );
    }
}

#[test]
fn database_url_matches_the_stored_format_and_carries_no_password() -> TestResult {
    let url = BootstrapConfig::parse(&raw_config().to_string())?.database_url();
    assert_eq!(
        url,
        "postgresql+psycopg://id-example-release@pg-example.postgres.database.azure.com/release_hub?sslmode=verify-full&sslrootcert=%2Fetc%2Fssl%2Fcerts%2Fca-certificates.crt"
    );
    let parsed = PgConnectionConfig::from_dsn(&url)?;
    assert_eq!(parsed.ssl_mode, PgSslMode::VerifyFull);
    assert!(parsed.password.is_empty());
    Ok(())
}

#[test]
fn principals_are_read_by_role_and_malformed_catalogs_stop() {
    let row = |raw: &str| vec![vec![Some(raw.to_string())]];
    let found = format!(r#"{{"rolename":"id-a","objectid":"{}"}}"#, RUNTIME_ID.to_uppercase());
    assert_eq!(principal_object_ids(&row(&found), "id-a"), Ok(vec![RUNTIME_ID.to_string()]));
    let other_spelling = format!(r#"{{"RolName":"id-a","ObjectId":"{RUNTIME_ID}"}}"#);
    assert_eq!(principal_object_ids(&row(&other_spelling), "id-b"), Ok(vec![]));
    assert_eq!(principal_object_ids(&row("[]"), "id-a"), Err("principal-catalog-record"));
    assert_eq!(principal_object_ids(&row("{}"), "id-a"), Err("principal-catalog-schema"));
    assert_eq!(
        principal_object_ids(&row(r#"{"rolename":"id-a","objectid":"x"}"#), "id-a"),
        Err("principal-object-id")
    );
}

#[tokio::test]
async fn secrets_are_created_once_and_never_replaced() -> TestResult {
    let secrets = Secrets::default();
    let vault = fake_vault(Arc::clone(&secrets)).await?;
    vault.ensure_database_url("postgresql://first").await?;
    let created = vault.ensure_signing_key().await?;
    assert!(is_ed25519_pem(&created.value));
    let again = vault.ensure_signing_key().await?;
    assert_eq!(again.value.as_str(), created.value.as_str());
    vault.ensure_database_url("postgresql://first").await?;
    assert_eq!(
        vault.ensure_database_url("postgresql://second").await.err(),
        Some("vault-secret-conflict")
    );
    secrets
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(SIGNING_SECRET.to_string(), String::from("not a key"));
    assert_eq!(vault.ensure_signing_key().await.err(), Some("signing-key-type"));
    let intruder = Vault::new(&vault.base, String::from("other"));
    assert_eq!(intruder.ensure_signing_key().await.err(), Some("vault-secret-read"));
    Ok(())
}

/// Runs the whole setup twice on a disposable server that has stand-ins for Azure's two
/// `pgaadauth` functions, then signs in as the Hub's role and migrates.
#[tokio::test]
#[ignore = "requires a disposable PostgreSQL server in FDAI_VALIDATION_DATABASE_URL"]
async fn bootstrap_then_migrate_on_postgresql() -> TestResult {
    let mut server = PgConnectionConfig::from_dsn(&std::env::var("FDAI_VALIDATION_DATABASE_URL")?)?;
    let suffix = std::process::id();
    let mut raw = raw_config();
    raw["database_name"] = json!(format!("hub_jobs_test_{suffix}"));
    raw["runtime_name"] = json!(format!("id-hub-jobs-test-{suffix}"));
    let config = BootstrapConfig::parse(&raw.to_string())?;
    let (database, role) = (config.database_name.clone(), config.runtime_name.clone());
    let mut admin = PgWireClient::connect(&server).await?;
    admin.simple_query(&format!("CREATE DATABASE {database};")).await?;
    server.database = database.clone();
    let outcome = bootstrap_and_migrate(&config, &server).await;
    admin
        .simple_query(&format!("DROP DATABASE {database} WITH (FORCE);"))
        .await?;
    admin.simple_query(&format!("DROP ROLE IF EXISTS \"{role}\";")).await?;
    outcome
}

async fn bootstrap_and_migrate(config: &BootstrapConfig, server: &PgConnectionConfig) -> TestResult {
    let mut admin = PgWireClient::connect(server).await?;
    // pg_catalog accepts new functions only from a superuser session with this setting.
    admin.simple_query("SET allow_system_table_mods = on").await?;
    admin
        .simple_query(
            "CREATE TABLE public.test_principals (rolename text, objectid text);
             CREATE FUNCTION pg_catalog.pgaadauth_list_principals(boolean)
               RETURNS SETOF public.test_principals LANGUAGE sql AS 'SELECT * FROM public.test_principals';
             CREATE FUNCTION pg_catalog.pgaadauth_create_principal_with_oid(name text, oid text, kind text, admin boolean, mfa boolean)
               RETURNS text LANGUAGE plpgsql AS $$ BEGIN
                 EXECUTE format('CREATE ROLE %I LOGIN PASSWORD ''runtime''', name);
                 INSERT INTO public.test_principals VALUES (name, oid); RETURN 'created'; END $$;",
        )
        .await?;
    let vault = fake_vault(Secrets::default()).await?;
    let first = initialize(config, server, &vault).await?;
    let second = initialize(config, server, &vault).await?;
    assert_eq!(first[1].value.as_str(), second[1].value.as_str());

    let mut ledger = HubPgLedger::from_dsn("release-hub", &config.database_url())?;
    ledger.cfg = PgConnectionConfig {
        user: config.runtime_name.clone(),
        password: String::from("runtime"),
        ..server.clone()
    };
    ledger.ensure_schema().await?;
    assert!(ledger.load_state_with_revision().await?.is_none());

    let mut other = config.clone();
    other.runtime_object_id = other.runtime_object_id.replace('1', "9");
    assert_eq!(initialize(&other, server, &vault).await.err(), Some("principal-conflict"));
    Ok(())
}
