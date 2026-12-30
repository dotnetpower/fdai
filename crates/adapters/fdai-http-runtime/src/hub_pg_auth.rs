// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Passwordless PostgreSQL sign-in for the Hubs.
//!
//! Azure Database for PostgreSQL takes a short-lived Entra token in the password field. The Hub
//! database URL therefore carries no password, and each connection gets a token for the Hub's own
//! managed identity.

use fdai_adapter_cloud::KeylessAzureAdapter;
use fdai_adapter_postgres::{PgConnectionConfig, PgSslMode};
use std::sync::OnceLock;

const ENV_CLIENT_ID: &str = "FDAI_HUB_MANAGED_IDENTITY_CLIENT_ID";
pub(crate) const POSTGRES_RESOURCE: &str = "https://ossrdbms-aad.database.windows.net";

/// Shares one token cache across every Hub database connection in the process.
fn adapter() -> Result<&'static KeylessAzureAdapter, String> {
    static ADAPTER: OnceLock<Result<KeylessAzureAdapter, &'static str>> = OnceLock::new();
    ADAPTER
        .get_or_init(|| KeylessAzureAdapter::try_new(None))
        .as_ref()
        .map_err(|e| (*e).to_string())
}

/// Returns `cfg` ready to connect. A URL with a password, or a process without a bound managed
/// identity, is used as it is; otherwise the password becomes a token for that identity.
pub async fn hub_pg_sign_in(cfg: &PgConnectionConfig) -> Result<PgConnectionConfig, String> {
    let client_id = std::env::var(ENV_CLIENT_ID).unwrap_or_default();
    sign_in_as(cfg, &client_id, None).await
}

async fn sign_in_as(
    cfg: &PgConnectionConfig,
    client_id: &str,
    token_endpoint: Option<&str>,
) -> Result<PgConnectionConfig, String> {
    if !cfg.password.is_empty() || client_id.trim().is_empty() {
        return Ok(cfg.clone());
    }
    // The token works on every server that trusts this identity, so it never travels to a host
    // whose certificate was not checked.
    if cfg.ssl_mode != PgSslMode::VerifyFull {
        return Err(String::from(
            "managed identity sign-in to PostgreSQL requires sslmode=verify-full",
        ));
    }
    let token = adapter()?
        .acquire_bearer_token_for_uami(POSTGRES_RESOURCE, client_id, token_endpoint)
        .await
        .map_err(|_| String::from("managed identity token for PostgreSQL is unavailable"))?;
    Ok(PgConnectionConfig {
        password: token,
        ..cfg.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::RawQuery, routing::get, Router};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    const HOST: &str = "postgresql+psycopg://id-hub@pg-example.postgres.database.azure.com/hub";

    async fn token_endpoint() -> Result<String, std::io::Error> {
        let app = Router::new().route(
            "/token",
            get(|RawQuery(query): RawQuery| async move {
                // Echoes the query so the test can see which identity and resource were asked for.
                format!(
                    r#"{{"access_token":"{}","expires_in":"3600"}}"#,
                    query.unwrap_or_default()
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/token", listener.local_addr()?);
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(url)
    }

    #[tokio::test]
    async fn passwordless_url_signs_in_with_the_bound_identity() -> TestResult {
        let cfg = PgConnectionConfig::from_dsn(&format!("{HOST}?sslmode=verify-full"))?;
        let endpoint = token_endpoint().await?;
        let signed = sign_in_as(&cfg, "client-a", Some(&endpoint)).await?;
        assert!(signed.password.contains("client_id=client-a"));
        assert!(signed.password.contains(POSTGRES_RESOURCE));
        assert_eq!((signed.user, signed.host), (cfg.user, cfg.host));
        Ok(())
    }

    #[tokio::test]
    async fn token_is_never_sent_without_a_verified_certificate() -> TestResult {
        for mode in ["disable", "prefer", "require", "verify-ca"] {
            let cfg = PgConnectionConfig::from_dsn(&format!("{HOST}?sslmode={mode}"))?;
            let refused = sign_in_as(&cfg, "client-a", Some("http://127.0.0.1:1/token")).await;
            assert!(refused.is_err_and(|e| e.contains("verify-full")), "{mode}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn password_urls_and_unbound_processes_stay_unchanged() -> TestResult {
        let with_password = PgConnectionConfig::from_dsn("postgres://u:p@127.0.0.1/hub")?;
        assert!(sign_in_as(&with_password, "client-a", None).await? == with_password);
        let local = PgConnectionConfig::from_dsn("postgres://u@127.0.0.1/hub")?;
        assert!(sign_in_as(&local, " ", None).await? == local);
        Ok(())
    }
}
