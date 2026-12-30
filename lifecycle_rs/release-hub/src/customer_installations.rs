// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use crate::hub_routes::{check_same_origin_mutation, err_resp, json_resp, read_strict_json_body};
use crate::hub_state::{
    is_hex_len, is_valid_semver, is_valid_sha256_digest, is_valid_uuid, sha256_hex, CatalogError,
    ReleaseHubState,
};
use fdai_http_runtime::axum::extract::{Path, Query, Request, State};
use fdai_http_runtime::axum::http::{header, HeaderMap, Method, StatusCode};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::axum::routing::{get, post};
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::hub_pg_auth::hub_pg_sign_in;
use fdai_http_runtime::pg_adapter::{pg_quote_literal as quote, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::rand::{SecureRandom, SystemRandom};
use fdai_http_runtime::{AuthError, OperatorPrincipalKind};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

mod document;
mod entitlements;

pub(crate) use document::DocumentRegistry;
use document::{NewSerial, Target};

const REGISTRY: &str = "/v1/customer-installations";
const CLAIM: &str = "/v1/customer-installations/claim";
const REPORT: &str = "/v1/customer-installations/observations";
/// Rows of one page; an answer holds one more when another page follows.
const PAGE_LIMIT: usize = 20;
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

type RegistryResult<T> = Result<T, CatalogError>;

pub(crate) fn uses_installation_auth(method: &Method, path: &str) -> bool {
    (method == Method::POST && matches!(path, CLAIM | REPORT | entitlements::REGISTER | entitlements::RESERVE))
        || (method == Method::GET && matches!(path, entitlements::DELIVERY | entitlements::INSTALLATION))
}

/// Where this Hub keeps the registry: PostgreSQL when configured, otherwise a document beside the catalog.
enum Registry<'a> {
    Postgres(&'a PgConnectionConfig),
    Document(&'a DocumentRegistry),
}

fn registry(st: &ReleaseHubState) -> RegistryResult<Registry<'_>> {
    if !st
        .remote_policy
        .remote_origin
        .as_deref()
        .is_some_and(|url| url.starts_with("https://"))
        || st.authenticator.mode_label() != "entra-jwt-rs256"
    {
        return Err(CatalogError::unavailable(
            "Customer installations require HTTPS and Entra sign-in.",
        ));
    }
    let issuers = &st.remote_policy.serial_issuer_ids;
    if issuers.is_empty() || !issuers.iter().all(|id| is_valid_uuid(id)) {
        return Err(CatalogError::unavailable(
            "Name the people who may issue installation serials in FDAI_CUSTOMER_REGISTRY_ISSUER_IDS.",
        ));
    }
    Ok(match &st.pg_ledger {
        Some(pg) => Registry::Postgres(&pg.cfg),
        None => Registry::Document(&st.installation_registry),
    })
}

/// The registry for a request that an installation makes with its credential or serial.
async fn installation_registry(st: &ReleaseHubState, claim: bool) -> RegistryResult<Registry<'_>> {
    let registry = registry(st)?;
    if let Registry::Document(document) = &registry {
        document.admit(claim).await?;
    }
    Ok(registry)
}

fn authorization(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
}

/// The object id of the signed-in person who may use the registry: named as an issuer, and either a
/// Contributor or Owner of the Hub application or one of its named operators.
async fn issuer(st: &ReleaseHubState, headers: &HeaderMap) -> RegistryResult<String> {
    let identity = st
        .authenticator
        .authenticate_hub_principal(authorization(headers), &[])
        .await
        .map_err(|error| {
            let status = match error {
                AuthError::Unauthenticated(_) => 401,
                AuthError::Forbidden(_) => 403,
            };
            CatalogError::new(status, "Customer serial issuer authorization failed.")
        })?;
    let trusted = st.remote_policy.is_named_operator(&identity)
        || identity
            .app_roles
            .iter()
            .any(|role| matches!(role.as_str(), "Contributor" | "Owner"));
    if identity.principal_kind != OperatorPrincipalKind::Human
        || !identity.authenticated_via_credential
        || !trusted
        || !st.remote_policy.serial_issuer_ids.contains(&identity.subject_id)
    {
        return Err(CatalogError::new(
            403,
            "Customer serial issuer authorization failed.",
        ));
    }
    uuid(&identity.subject_id).map(String::from)
}

async fn query(cfg: &PgConnectionConfig, sql: &str) -> RegistryResult<Option<Value>> {
    let rows = tokio::time::timeout(Duration::from_secs(8), async {
        let mut connection = PgWireClient::connect(&hub_pg_sign_in(cfg).await?).await?;
        connection.simple_query(sql).await
    })
    .await
    .map_err(|_| {
        CatalogError::unavailable("Customer registry request timed out; reconcile before retrying.")
    })?
    .map_err(|_| CatalogError::unavailable("Customer registry storage is unavailable."))?
    .rows;
    rows.first()
        .and_then(|row| row.first())
        .and_then(Option::as_ref)
        .map(|raw| {
            serde_json::from_str(raw).map_err(|_| {
                CatalogError::unavailable("Customer registry returned an invalid record.")
            })
        })
        .transpose()
}

pub async fn migrate() -> Result<(), &'static str> {
    let dsn = std::env::var("FDAI_RELEASE_HUB_DATABASE_URL").map_err(|_| {
        "FDAI_RELEASE_HUB_DATABASE_URL is required for customer installation migration."
    })?;
    let cfg = PgConnectionConfig::from_dsn(&dsn)
        .map_err(|_| "Invalid Release Hub database configuration.")?;
    query(&cfg, include_str!("customer_installations.sql"))
        .await
        .map_err(|_| "Customer installation schema migration was not confirmed.")?;
    Ok(())
}

fn record(value: Option<Value>) -> RegistryResult<Value> {
    value.ok_or_else(|| CatalogError::unavailable("Customer registry did not return a result."))
}

fn serial_code(random: [u8; 10]) -> String {
    let mut serial = String::with_capacity(19);
    for (group_index, group) in random.chunks_exact(5).enumerate() {
        let value = u64::from_be_bytes([0, 0, 0, group[0], group[1], group[2], group[3], group[4]]);
        for i in 0..8 {
            if i == 4 || (i == 0 && group_index == 1) {
                serial.push('-');
            }
            serial.push(ALPHABET[((value >> (35 - i * 5)) & 31) as usize] as char);
        }
    }
    serial
}

fn random<const N: usize>() -> RegistryResult<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| CatalogError::unavailable("Could not generate an installation identifier."))?;
    Ok(bytes)
}

fn serial_digest(value: &str) -> RegistryResult<String> {
    let serial = value.trim().to_ascii_uppercase();
    if serial.len() != 19
        || !serial.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 4 | 9 | 14) {
                b == b'-'
            } else {
                ALPHABET.contains(&b)
            }
        })
    {
        return Err(CatalogError::new(
            401,
            "Installation enrollment was not accepted.",
        ));
    }
    Ok(sha256_hex(serial.as_bytes()))
}

fn credential_digest(headers: &HeaderMap) -> RegistryResult<String> {
    let value = authorization(headers)
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|value| is_hex_len(value, 64))
        .ok_or_else(|| CatalogError::new(401, "Installation authorization required."))?;
    Ok(sha256_hex(value.as_bytes()))
}

fn text(value: &str) -> RegistryResult<&str> {
    if value.trim() != value
        || !(1..=120).contains(&value.chars().count())
        || value.chars().any(|c| c.is_control() || c == '\\')
    {
        return Err(CatalogError::unprocessable(
            "Use 1 to 120 display characters.",
        ));
    }
    Ok(value)
}

fn uuid(value: &str) -> RegistryResult<&str> {
    if !is_valid_uuid(value) || value == "00000000-0000-0000-0000-000000000000" {
        return Err(CatalogError::unprocessable(
            "A nonzero lowercase UUID is required.",
        ));
    }
    Ok(value)
}

fn uuid_sql(value: &str) -> String {
    format!("{}::uuid", quote(value))
}

async fn input<T: DeserializeOwned>(request: Request) -> RegistryResult<T> {
    let (_, values) = read_strict_json_body(request, 4096).await?;
    serde_json::from_value(Value::Object(values))
        .map_err(|_| CatalogError::unprocessable("Invalid customer installation input."))
}

fn respond(result: RegistryResult<Value>, status: StatusCode) -> Response {
    match result {
        Ok(value) => json_resp(
            status,
            &value,
            &[("cache-control", "no-store".into())],
            false,
        ),
        Err(error) => err_resp(&error),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    customer_name: String,
    label: String,
}

async fn issue(State(st): State<Arc<ReleaseHubState>>, request: Request) -> Response {
    let result = async {
        let registry = registry(&st)?;
        check_same_origin_mutation(request.headers())?;
        let actor = issuer(&st, request.headers()).await?;
        let body = input::<Issue>(request).await?;
        let serial = serial_code(random()?);
        let id = String::from("ins-")
            + &random::<16>()?
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
        let new = NewSerial {
            installation_id: &id,
            customer_name: text(&body.customer_name)?,
            label: text(&body.label)?,
            serial: &serial,
            serial_digest: &serial_digest(&serial)?,
            serial_suffix: &serial[15..],
        };
        match registry {
            Registry::Document(document) => document.issue(&new, &actor).await?,
            Registry::Postgres(cfg) => {
                let (install, name, label) = (quote(&id), quote(new.customer_name), quote(new.label));
                let (digest, suffix) = (quote(new.serial_digest), quote(new.serial_suffix));
                let actor = uuid_sql(&actor);
                record(query(cfg, &format!(
                    "INSERT INTO fdai_release_installation_serials
                 (installation_id, customer_name, label, serial_digest, serial_suffix, issued_by, expires_at)
             VALUES ({install}, {name}, {label}, {digest}, {suffix}, {actor}, 'infinity')
             RETURNING jsonb_build_object('installation_id', installation_id)::text"
                )).await?)?
            }
        };
        Ok(json!({"installation_id": id, "serial": serial}))
    }
    .await;
    respond(result, StatusCode::CREATED)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    #[serde(default)]
    offset: u32,
}

async fn list(
    State(st): State<Arc<ReleaseHubState>>,
    Query(page): Query<Page>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let registry = registry(&st)?;
        issuer(&st, &headers).await?;
        let offset = page.offset;
        if offset > 10_000 {
            return Err(CatalogError::bad_request("Installation page offset is out of range."));
        }
        let cfg = match registry {
            Registry::Document(document) => return document.list(offset).await,
            Registry::Postgres(cfg) => cfg,
        };
        record(query(cfg, &format!(
            "SELECT COALESCE(jsonb_agg(to_jsonb(page)), '[]')::text
             FROM (SELECT i.installation_id, i.customer_name, i.label, i.serial_suffix,
                          i.issued_at, NULLIF(i.expires_at, 'infinity') AS expires_at, i.claimed_at, i.revoked_at, i.tenant_id,
                          i.subscription_id, latest.release_version, latest.image_digest,
                          latest.observed_at, latest.received_at
                   FROM fdai_release_installation_serials i
                   LEFT JOIN LATERAL (
                       SELECT release_version, image_digest, observed_at, received_at
                       FROM fdai_release_installation_observations o WHERE o.installation_id = i.installation_id
                       ORDER BY observed_at DESC LIMIT 1
                   ) latest ON true
                   ORDER BY i.issued_at DESC, i.installation_id LIMIT 21 OFFSET {offset}) page"
        )).await?)
    }.await;
    respond(result, StatusCode::OK)
}

async fn revoke(
    State(st): State<Arc<ReleaseHubState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let registry = registry(&st)?;
        check_same_origin_mutation(&headers)?;
        let actor = issuer(&st, &headers).await?;
        let id = installation_id(&id)?;
        let cfg = match registry {
            Registry::Document(document) => return document.revoke(id, &actor).await,
            Registry::Postgres(cfg) => cfg,
        };
        let (id, actor) = (quote(id), uuid_sql(&actor));
        query(cfg, &format!(
            "UPDATE fdai_release_installation_serials
             SET revoked_at = COALESCE(revoked_at, statement_timestamp()), revoked_by = COALESCE(revoked_by, {actor})
             WHERE installation_id = {id} RETURNING jsonb_build_object('revoked_at', revoked_at)::text"
        )).await?.ok_or_else(|| CatalogError::new(404, "Installation not found."))
    }.await;
    respond(result, StatusCode::OK)
}

async fn history(
    State(st): State<Arc<ReleaseHubState>>,
    Path(id): Path<String>,
    Query(page): Query<Page>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let registry = registry(&st)?;
        issuer(&st, &headers).await?;
        let id = installation_id(&id)?;
        let offset = page.offset;
        if offset > 10_000 {
            return Err(CatalogError::bad_request(
                "Observation page offset is out of range.",
            ));
        }
        let cfg = match registry {
            Registry::Document(document) => return document.history(id, offset).await,
            Registry::Postgres(cfg) => cfg,
        };
        let id = quote(id);
        record(
            query(
                cfg,
                &format!(
                    "SELECT COALESCE(jsonb_agg(to_jsonb(page)), '[]')::text
             FROM (SELECT release_version, image_digest, observed_at, received_at
                   FROM fdai_release_installation_observations WHERE installation_id = {id}
                   ORDER BY observed_at DESC LIMIT 21 OFFSET {offset}) page"
                ),
            )
            .await?,
        )
    }
    .await;
    respond(result, StatusCode::OK)
}

fn installation_id(id: &str) -> RegistryResult<&str> {
    if !id
        .strip_prefix("ins-")
        .is_some_and(|value| is_hex_len(value, 32))
    {
        return Err(CatalogError::bad_request(
            "Invalid installation identifier.",
        ));
    }
    Ok(id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    serial: String,
    tenant_id: String,
    subscription_id: String,
}

async fn claim(State(st): State<Arc<ReleaseHubState>>, request: Request) -> Response {
    let result = async {
        let registry = installation_registry(&st, true).await?;
        check_same_origin_mutation(request.headers())?;
        let credential = credential_digest(request.headers())?;
        let body = input::<Claim>(request).await?;
        let serial = serial_digest(&body.serial)?;
        let target = Target {
            credential_digest: &credential,
            tenant_id: uuid(&body.tenant_id)?,
            subscription_id: uuid(&body.subscription_id)?,
        };
        let cfg = match registry {
            Registry::Document(document) => return document.claim(&serial, &target).await,
            Registry::Postgres(cfg) => cfg,
        };
        let (credential, serial) = (quote(&credential), quote(&serial));
        let (tenant, subscription) = (uuid_sql(target.tenant_id), uuid_sql(target.subscription_id));
        // The shared budget and binding are atomic across server replicas.
        let result = record(query(cfg, &format!(
            "WITH budget AS (
                 INSERT INTO fdai_release_installation_claim_budget(minute, requests)
                 VALUES (date_trunc('minute', statement_timestamp()), 1)
                 ON CONFLICT (minute) DO UPDATE SET requests = fdai_release_installation_claim_budget.requests + 1
                 WHERE fdai_release_installation_claim_budget.requests < 60 RETURNING 1
             ), prune AS (
                 DELETE FROM fdai_release_installation_claim_budget
                 WHERE minute < date_trunc('minute', statement_timestamp()) - interval '1 hour'
             ), bound AS (
                 UPDATE fdai_release_installation_serials SET claimed_at = COALESCE(claimed_at, statement_timestamp()),
                        credential_digest = {credential}, tenant_id = {tenant}, subscription_id = {subscription}
                 WHERE serial_digest = {serial} AND revoked_at IS NULL AND EXISTS (SELECT 1 FROM budget)
                   AND ((claimed_at IS NULL AND expires_at > statement_timestamp()) OR
                        (credential_digest = {credential} AND tenant_id = {tenant} AND subscription_id = {subscription}))
                 RETURNING installation_id
             ) SELECT jsonb_build_object('allowed', EXISTS (SELECT 1 FROM budget),
                       'installation_id', (SELECT installation_id FROM bound))::text"
        )).await?)?;
        if result["allowed"] == false {
            return Err(CatalogError::new(429, "Installation enrollment is temporarily rate limited."));
        }
        let id = result["installation_id"].as_str()
            .ok_or_else(|| CatalogError::new(401, "Installation enrollment was not accepted."))?;
        Ok(json!({"installation_id": id, "enrolled": true}))
    }.await;
    respond(result, StatusCode::OK)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    installation_id: String,
    tenant_id: String,
    subscription_id: String,
    release_version: String,
    image_digest: String,
    observed_unix_seconds: u64,
}

fn check_release(version: &str, digest: &str) -> RegistryResult<()> {
    if version.len() > 80 || !is_valid_semver(version) || !is_valid_sha256_digest(digest) {
        return Err(CatalogError::unprocessable(
            "Use a valid Release version and SHA-256 image digest.",
        ));
    }
    Ok(())
}

async fn observe(State(st): State<Arc<ReleaseHubState>>, request: Request) -> Response {
    let result = async {
        let registry = installation_registry(&st, false).await?;
        check_same_origin_mutation(request.headers())?;
        let credential = credential_digest(request.headers())?;
        let body = input::<Observation>(request).await?;
        let id = installation_id(&body.installation_id)?;
        let target = Target {
            credential_digest: &credential,
            tenant_id: uuid(&body.tenant_id)?,
            subscription_id: uuid(&body.subscription_id)?,
        };
        let (version, digest) = (body.release_version.as_str(), body.image_digest.as_str());
        check_release(version, digest)?;
        let now = crate::hub_state::now_unix_secs();
        let timestamp = body.observed_unix_seconds;
        if timestamp < now.saturating_sub(3600) || timestamp > now.saturating_add(60) {
            return Err(CatalogError::unprocessable("Installation observation is outside the accepted time window."));
        }
        let cfg = match registry {
            Registry::Document(document) => {
                return document.observe(id, &target, version, digest, timestamp).await;
            }
            Registry::Postgres(cfg) => cfg,
        };
        let (id, credential, version, digest) = (quote(id), quote(&credential), quote(version), quote(digest));
        let (tenant, subscription) = (uuid_sql(target.tenant_id), uuid_sql(target.subscription_id));
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every text is a quoted literal and the time is a number
        let result = record(query(cfg, &format!(
            "WITH registered AS (
                 SELECT installation_id FROM fdai_release_installation_serials
                 WHERE installation_id = {id} AND credential_digest = {credential} AND revoked_at IS NULL
                   AND tenant_id = {tenant} AND subscription_id = {subscription}
                 FOR SHARE
             ), observed AS (
                 INSERT INTO fdai_release_installation_observations
                     (installation_id, release_version, image_digest, observed_at)
                 SELECT installation_id, {version}, {digest}, to_timestamp({timestamp}) FROM registered
                 ON CONFLICT (installation_id, observed_at) DO UPDATE SET
                     release_version = fdai_release_installation_observations.release_version
                 WHERE fdai_release_installation_observations.release_version = EXCLUDED.release_version
                   AND fdai_release_installation_observations.image_digest = EXCLUDED.image_digest
                 RETURNING received_at
             ) SELECT jsonb_build_object('authorized', EXISTS (SELECT 1 FROM registered),
                     'received_at', (SELECT received_at FROM observed))::text"
        )).await?)?;
        if result["authorized"] != true {
            return Err(CatalogError::new(403, "Installation authorization or target does not match."));
        }
        if result["received_at"].is_null() {
            return Err(CatalogError::new(409, "Observation conflicts with the existing record for that time."));
        }
        Ok(json!({"received_at": result["received_at"]}))
    }.await;
    respond(result, StatusCode::OK)
}

pub(crate) fn routes() -> Router<Arc<ReleaseHubState>> {
    Router::new()
        .merge(entitlements::routes())
        .route(REGISTRY, get(list).post(issue))
        .route("/v1/customer-installations/{id}/revoke", post(revoke))
        .route("/v1/customer-installations/{id}/observations", get(history))
        .route(CLAIM, post(claim))
        .route(REPORT, post(observe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_format_encodes_all_eighty_bits_and_canonicalizes_input() {
        assert_eq!(serial_code([0; 10]), "AAAA-AAAA-AAAA-AAAA");
        assert_eq!(serial_code([255; 10]), "9999-9999-9999-9999");
        for bit in 0..80 {
            let mut input = [0; 10];
            input[bit / 8] = 1 << (bit % 8);
            assert_ne!(serial_code(input), serial_code([0; 10]));
        }
        assert_eq!(
            serial_digest("abcd-efgh-jklm-npqr").unwrap(),
            serial_digest("ABCD-EFGH-JKLM-NPQR").unwrap()
        );
        assert!(serial_digest("ABCI-EFGH-JKLM-NPQR").is_err());
    }

    #[test]
    fn only_exact_installation_post_routes_use_installation_auth() {
        assert!(uses_installation_auth(&Method::POST, CLAIM));
        assert!(uses_installation_auth(&Method::POST, REPORT));
        assert!(uses_installation_auth(&Method::POST, entitlements::REGISTER));
        assert!(uses_installation_auth(&Method::POST, entitlements::RESERVE));
        assert!(uses_installation_auth(&Method::GET, entitlements::DELIVERY));
        assert!(!uses_installation_auth(&Method::POST, entitlements::DELIVERY));
        assert!(!uses_installation_auth(&Method::GET, CLAIM));
        assert!(!uses_installation_auth(&Method::POST, REGISTRY));
        assert!(!uses_installation_auth(
            &Method::POST,
            "/v1/customer-installations/claim/extra"
        ));
    }

    #[test]
    fn observation_requires_an_exact_release_version_and_image_digest() {
        let digest = format!("sha256:{}", "a".repeat(64));
        assert!(check_release("1.2.3", &digest).is_ok());
        assert!(check_release("latest", &digest).is_err());
        assert!(check_release("1.2.3", "sha256:short").is_err());
    }
}
