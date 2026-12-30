// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::document::{Recipient, Target};
use super::{
    credential_digest, input, installation_id, installation_registry, issuer, query, record,
    registry, respond, uuid, uuid_sql, Registry, RegistryResult,
};
use crate::hub_routes::{check_same_origin_mutation, read_strict_json_body};
use crate::hub_state::{is_hex_len, sha256_hex, CatalogError, ReleaseHubState};
use fdai_http_runtime::axum::extract::{Path, Request, State};
use fdai_http_runtime::axum::http::{HeaderMap, StatusCode};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::axum::routing::{get, post};
use fdai_http_runtime::axum::Router;
use fdai_http_runtime::base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use fdai_http_runtime::installation_entitlement_transport::inspect_entitlement_carrier;
use fdai_http_runtime::pg_adapter::pg_quote_literal as quote;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) const REGISTER: &str = "/v1/customer-installations/entitlement-recipient";
pub(super) const DELIVERY: &str = "/v1/customer-installations/entitlement-delivery";
pub(super) const RESERVE: &str = "/v1/customer-installations/entitlement-reservation";
pub(super) const INSTALLATION: &str = "/v1/customer-installations/entitlement-installation";
const MAX_CARRIER: usize = 16_384;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipientInput {
    installation_id: String,
    tenant_id: String,
    subscription_id: String,
    installation_binding: String,
    deployment_binding: String,
    public_key: String,
}

fn binding(value: &str) -> RegistryResult<&str> {
    if !is_hex_len(value, 64) || !value.bytes().any(|b| b != b'0') {
        return Err(CatalogError::unprocessable(
            "An exact installation binding is required.",
        ));
    }
    Ok(value)
}

fn fingerprint(encoded: &str) -> RegistryResult<String> {
    let public = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| CatalogError::unprocessable("Invalid entitlement recipient public key."))?;
    if public.len() != 32
        || public.iter().all(|byte| *byte == 0)
        || URL_SAFE_NO_PAD.encode(&public) != encoded
    {
        return Err(CatalogError::unprocessable(
            "Invalid entitlement recipient public key.",
        ));
    }
    Ok(sha256_hex(&public))
}

async fn register(State(st): State<Arc<ReleaseHubState>>, request: Request) -> Response {
    let result = async {
        let registry = installation_registry(&st, false).await?;
        check_same_origin_mutation(request.headers())?;
        let credential = credential_digest(request.headers())?;
        let body = input::<RecipientInput>(request).await?;
        let id = installation_id(&body.installation_id)?;
        let target = Target {
            credential_digest: &credential,
            tenant_id: uuid(&body.tenant_id)?,
            subscription_id: uuid(&body.subscription_id)?,
        };
        let recipient = Recipient {
            installation_binding: String::from(binding(&body.installation_binding)?),
            deployment_binding: String::from(binding(&body.deployment_binding)?),
            fingerprint: fingerprint(&body.public_key)?,
            public_key: body.public_key.clone(),
        };
        let cfg = match registry {
            Registry::Document(document) => return document.register_recipient(id, &target, &recipient).await,
            Registry::Postgres(cfg) => cfg,
        };
        let (id, credential) = (quote(id), quote(&credential));
        let (tenant, subscription) = (uuid_sql(target.tenant_id), uuid_sql(target.subscription_id));
        let installation = quote(&recipient.installation_binding);
        let deployment = quote(&recipient.deployment_binding);
        let (fingerprint, public) = (quote(&recipient.fingerprint), quote(&recipient.public_key));
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every value is a quoted literal
        let result = record(query(cfg, &format!(
            "WITH registered AS (
                SELECT installation_id FROM fdai_release_installation_serials
                WHERE installation_id = {id} AND credential_digest = {credential}
                  AND revoked_at IS NULL AND tenant_id = {tenant} AND subscription_id = {subscription}
                FOR SHARE
             ), recipient AS (
                INSERT INTO fdai_release_entitlement_recipients
                    (installation_id, installation_binding, deployment_binding, fingerprint, public_key)
                SELECT installation_id, {installation}, {deployment}, {fingerprint}, {public} FROM registered
                ON CONFLICT (installation_id) DO UPDATE SET fingerprint = fdai_release_entitlement_recipients.fingerprint
                WHERE fdai_release_entitlement_recipients.installation_binding = EXCLUDED.installation_binding
                  AND fdai_release_entitlement_recipients.deployment_binding = EXCLUDED.deployment_binding
                  AND fdai_release_entitlement_recipients.public_key = EXCLUDED.public_key
                RETURNING fingerprint
             ) SELECT jsonb_build_object('authorized', EXISTS (SELECT 1 FROM registered),
                 'recipient_fingerprint', (SELECT fingerprint FROM recipient))::text"
        )).await?)?;
        if result["authorized"] != true {
            return Err(CatalogError::new(403, "Installation authorization or target does not match."));
        }
        let fingerprint = result["recipient_fingerprint"].as_str()
            .ok_or_else(|| CatalogError::new(409, "An original entitlement recipient already binds this installation."))?;
        Ok(json!({"recipient_fingerprint": fingerprint}))
    }.await;
    respond(result, StatusCode::OK)
}

async fn recipient(
    State(st): State<Arc<ReleaseHubState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let registry = registry(&st)?;
        issuer(&st, &headers).await?;
        let id = installation_id(&id)?;
        let cfg = match registry {
            Registry::Document(document) => return document.recipient(id).await,
            Registry::Postgres(cfg) => cfg,
        };
        let id = quote(id);
        query(cfg, &format!(
            "SELECT jsonb_build_object('installation_binding', r.installation_binding,
                     'deployment_binding', r.deployment_binding, 'recipient_fingerprint', r.fingerprint,
                     'public_key', r.public_key, 'staged_carrier_digest', c.carrier_digest,
                     'delivery_reserved', c.reserved_at IS NOT NULL)::text
             FROM fdai_release_entitlement_recipients r JOIN fdai_release_installation_serials i USING (installation_id)
             LEFT JOIN fdai_release_entitlement_carriers c USING (installation_id)
             WHERE installation_id = {id} AND i.revoked_at IS NULL"
        )).await?.ok_or_else(|| CatalogError::new(404, "Installation entitlement recipient not found."))
    }.await;
    respond(result, StatusCode::OK)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StageInput {
    carrier: String,
    #[serde(default)]
    expected_carrier_digest: Option<String>,
}

fn carrier_bindings(carrier: &str) -> RegistryResult<(String, String, String)> {
    if carrier.is_empty() || carrier.len() > MAX_CARRIER {
        return Err(CatalogError::unprocessable(
            "Invalid entitlement carrier size.",
        ));
    }
    let header = inspect_entitlement_carrier(carrier.as_bytes()).map_err(|_| {
        CatalogError::unprocessable("Invalid opaque installation entitlement carrier.")
    })?;
    Ok((
        String::from(binding(header.recipient.installation_binding())?),
        String::from(binding(header.recipient.deployment_binding())?),
        String::from(binding(header.recipient.fingerprint())?),
    ))
}

async fn stage(
    State(st): State<Arc<ReleaseHubState>>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let registry = registry(&st)?;
        check_same_origin_mutation(request.headers())?;
        let actor = issuer(&st, request.headers()).await?;
        let id = installation_id(&id)?;
        let (_, document) = read_strict_json_body(request, 24_576).await?;
        let body: StageInput = serde_json::from_value(Value::Object(document))
            .map_err(|_| CatalogError::unprocessable("Invalid entitlement carrier input."))?;
        let (installation, deployment, fingerprint) = carrier_bindings(&body.carrier)?;
        let digest = sha256_hex(body.carrier.as_bytes());
        let expected = body.expected_carrier_digest.as_deref().map(binding).transpose()?;
        // All envelope fields are opaque ASCII strings. Do not send control characters or SQL escapes.
        if body.carrier.bytes().any(|byte| !byte.is_ascii_graphic() || byte == b'\\') {
            return Err(CatalogError::unprocessable("Use the compact ASCII issuer carrier."));
        }
        let cfg = match registry {
            Registry::Document(document) => {
                let bindings = (installation.as_str(), deployment.as_str(), fingerprint.as_str());
                return document.stage(id, &actor, bindings, (&body.carrier, &digest), expected).await;
            }
            Registry::Postgres(cfg) => cfg,
        };
        let (id, actor) = (quote(id), uuid_sql(&actor));
        let (installation, deployment) = (quote(&installation), quote(&deployment));
        let (fingerprint, digest) = (quote(&fingerprint), quote(&digest));
        let expected = expected.map_or_else(|| String::from("NULL::text"), quote);
        let carrier = quote(&body.carrier);
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every value is a quoted literal
        query(cfg, &format!(
            "WITH eligible AS (
                SELECT i.installation_id FROM fdai_release_entitlement_recipients r
                JOIN fdai_release_installation_serials i USING (installation_id)
                WHERE i.installation_id = {id} AND i.revoked_at IS NULL
                  AND r.installation_binding = {installation} AND r.deployment_binding = {deployment}
                  AND r.fingerprint = {fingerprint}
                FOR SHARE OF i
             ) INSERT INTO fdai_release_entitlement_carriers
                 (installation_id, carrier, carrier_digest, staged_by)
             SELECT installation_id, {carrier}, {digest}, {actor} FROM eligible
             ON CONFLICT (installation_id) DO UPDATE
             SET carrier = EXCLUDED.carrier, carrier_digest = EXCLUDED.carrier_digest,
                 staged_by = CASE WHEN fdai_release_entitlement_carriers.carrier_digest = EXCLUDED.carrier_digest
                                  THEN fdai_release_entitlement_carriers.staged_by ELSE EXCLUDED.staged_by END,
                 staged_at = CASE WHEN fdai_release_entitlement_carriers.carrier_digest = EXCLUDED.carrier_digest
                                  THEN fdai_release_entitlement_carriers.staged_at ELSE EXCLUDED.staged_at END
             WHERE (fdai_release_entitlement_carriers.carrier_digest = EXCLUDED.carrier_digest
                 AND fdai_release_entitlement_carriers.carrier = EXCLUDED.carrier)
                 OR (fdai_release_entitlement_carriers.reserved_at IS NULL
                 AND fdai_release_entitlement_carriers.carrier_digest = {expected})
             RETURNING jsonb_build_object('carrier_digest', carrier_digest, 'staged_at', staged_at)::text"
        )).await?.ok_or_else(|| CatalogError::new(409, "The opaque carrier conflicts with the original recipient or existing delivery."))
    }.await;
    respond(result, StatusCode::OK)
}

async fn delivery(State(st): State<Arc<ReleaseHubState>>, headers: HeaderMap) -> Response {
    let result = async {
        let registry = installation_registry(&st, false).await?;
        let credential = credential_digest(&headers)?;
        let cfg = match registry {
            Registry::Document(document) => return document.delivery(&credential).await,
            Registry::Postgres(cfg) => cfg,
        };
        let credential = quote(&credential);
        query(
            cfg,
            &format!(
                "SELECT jsonb_build_object('carrier', carrier)::text
             FROM fdai_release_installation_serials i
             LEFT JOIN fdai_release_entitlement_carriers c USING (installation_id)
             WHERE i.credential_digest = {credential} AND i.revoked_at IS NULL"
            ),
        )
        .await?
        .ok_or_else(|| CatalogError::new(403, "Installation authorization required."))
    }
    .await;
    respond(result, StatusCode::OK)
}

async fn installation(State(st): State<Arc<ReleaseHubState>>, headers: HeaderMap) -> Response {
    let result = async {
        let registry = installation_registry(&st, false).await?;
        let credential = credential_digest(&headers)?;
        let cfg = match registry {
            Registry::Document(document) => return document.installation(&credential).await,
            Registry::Postgres(cfg) => cfg,
        };
        let credential = quote(&credential);
        let binding = query(cfg, &format!(
            "SELECT jsonb_build_object('installation_id', installation_id, 'tenant_id', tenant_id,
                'subscription_id', subscription_id)::text
             FROM fdai_release_installation_serials WHERE credential_digest = {credential} AND revoked_at IS NULL"
        )).await?;
        Ok(json!({"installation": binding}))
    }.await;
    respond(result, StatusCode::OK)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReservationInput {
    carrier_digest: String,
}

async fn reserve(State(st): State<Arc<ReleaseHubState>>, request: Request) -> Response {
    let result = async {
        let registry = installation_registry(&st, false).await?;
        check_same_origin_mutation(request.headers())?;
        let credential = credential_digest(request.headers())?;
        let body = input::<ReservationInput>(request).await?;
        let digest = binding(&body.carrier_digest)?;
        let cfg = match registry {
            Registry::Document(document) => return document.reserve(&credential, digest).await,
            Registry::Postgres(cfg) => cfg,
        };
        let (credential, digest) = (quote(&credential), quote(digest));
        let outcome = record(query(cfg, &format!(
            "WITH registered AS (
                SELECT installation_id FROM fdai_release_installation_serials
                WHERE credential_digest = {credential} AND revoked_at IS NULL FOR SHARE
             ), reserved AS (
                UPDATE fdai_release_entitlement_carriers c
                SET reserved_at = COALESCE(c.reserved_at, statement_timestamp())
                FROM registered WHERE c.installation_id = registered.installation_id AND c.carrier_digest = {digest}
                RETURNING c.carrier_digest
             ) SELECT jsonb_build_object('authorized', EXISTS (SELECT 1 FROM registered),
                     'carrier_digest', (SELECT carrier_digest FROM reserved))::text"
        )).await?)?;
        if outcome["authorized"] != true {
            return Err(CatalogError::new(403, "Installation authorization required."));
        }
        let digest = outcome["carrier_digest"].as_str()
            .ok_or_else(|| CatalogError::new(409, "The staged entitlement changed before reservation."))?;
        Ok(json!({"carrier_digest": digest}))
    }.await;
    respond(result, StatusCode::OK)
}

pub(super) fn routes() -> Router<Arc<ReleaseHubState>> {
    Router::new()
        .route(REGISTER, post(register))
        .route(DELIVERY, get(delivery))
        .route(INSTALLATION, get(installation))
        .route(RESERVE, post(reserve))
        .route(
            "/v1/customer-installations/{id}/entitlement-recipient",
            get(recipient),
        )
        .route(
            "/v1/customer-installations/{id}/entitlement-delivery",
            post(stage),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_checks_the_exact_public_recipient_bytes() {
        let public = [9_u8; 32];
        let encoded = URL_SAFE_NO_PAD.encode(public);
        assert_eq!(fingerprint(&encoded).ok(), Some(sha256_hex(&public)));
        assert!(fingerprint(&format!("{encoded}=")).is_err());
        assert!(fingerprint(&URL_SAFE_NO_PAD.encode([0_u8; 32])).is_err());
    }

    #[test]
    fn transport_rejects_raw_licenses_and_non_entitlement_purpose(
    ) -> Result<(), Box<dyn std::error::Error>> {
        use fdai_http_runtime::installation_entitlement_transport as codec;
        let public = codec::entitlement_recipient_public_key(&[7; 32]);
        let scope = codec::entitlement_recipient(&public, &"a".repeat(64), &"b".repeat(64))?;
        let envelope = String::from_utf8(codec::seal_entitlement_token(
            b"test-only.fixture",
            &scope,
            &public,
        )?)?;
        assert!(carrier_bindings(&envelope).is_ok());
        assert!(carrier_bindings(
            &envelope.replace(codec::ENTITLEMENT_CARRIER_PURPOSE, "unrelated")
        )
        .is_err());
        assert!(carrier_bindings("not-a-carrier.fixture").is_err());
        Ok(())
    }
}
