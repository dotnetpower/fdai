// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_http_runtime::base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine as _,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::{header::HeaderValue, Method, Request, Uri};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::installation_entitlement_transport as codec;
use fdai_http_runtime::serde_json::{self, json, Value};
use serde::Deserialize;
use std::io::Read;
use std::path::Path;

const RECIPIENT_PATH: &str = "/v1/customer-installations/entitlement-recipient";
const DELIVERY_PATH: &str = "/v1/customer-installations/entitlement-delivery";
const RESERVATION_PATH: &str = "/v1/customer-installations/entitlement-reservation";
const INSTALLATION_PATH: &str = "/v1/customer-installations/entitlement-installation";
pub(super) const MAX_CARRIER: usize = 16_384;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeliveryScope {
    installation_id: Option<String>,
    tenant_id: String,
    subscription_id: String,
    lifecycle_installation_id: String,
}

struct ConnectedDelivery {
    origin: String,
    scope: DeliveryScope,
    credential: HeaderValue,
}

pub(super) struct CarrierDelivery {
    connected: Option<ConnectedDelivery>,
    private_key: [u8; 32],
}

pub(super) fn staged_carrier_input() -> Result<Option<String>, &'static str> {
    let Some(raw) = deployment_input(
        "FDAI_STAGED_ENTITLEMENT_CARRIER_FILE",
        "FDAI_RUNTIME_ENTITLEMENT_CARRIER",
        MAX_CARRIER as u64,
        false,
    )?
    else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !trimmed
        .bytes()
        .all(|byte| byte.is_ascii_graphic() && byte != b'\\')
    {
        return Err("The staged entitlement carrier must use compact ASCII encoding.");
    }
    Ok(Some(trimmed.to_owned()))
}

pub(super) fn flat_file(path: &Path, max: u64, private: bool) -> Result<String, &'static str> {
    let metadata =
        std::fs::metadata(path).map_err(|_| "Entitlement delivery input is unavailable.")?;
    if !metadata.is_file() || metadata.len() > max {
        return Err("Entitlement delivery input must be a bounded regular file.");
    }
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("Entitlement key and credential files must be owner-only.");
        }
    }
    let file =
        std::fs::File::open(path).map_err(|_| "Entitlement delivery input is unavailable.")?;
    let mut body = String::new();
    file.take(max + 1)
        .read_to_string(&mut body)
        .map_err(|_| "Invalid entitlement delivery input.")?;
    if body.len() as u64 > max {
        return Err("Entitlement delivery input exceeds its size limit.");
    }
    Ok(body)
}

pub(super) fn deployment_input(
    file_name: &str,
    provider_name: &str,
    max: u64,
    private: bool,
) -> Result<Option<String>, &'static str> {
    let file = std::env::var_os(file_name);
    let provider = std::env::var_os(provider_name);
    match (file, provider) {
        (None, None) => Ok(None),
        (Some(path), None) => flat_file(Path::new(&path), max, private).map(Some),
        (None, Some(value)) => {
            let value = value
                .into_string()
                .map_err(|_| "Invalid platform-provided licensing input.")?;
            if value.is_empty() || value.len() as u64 > max {
                return Err("Invalid platform-provided licensing input size.");
            }
            Ok(Some(value))
        }
        (Some(_), Some(_)) => Err("Configure only one provider or file for each licensing input."),
    }
}

fn parse_private_key(pem: &str) -> Option<[u8; 32]> {
    let mut lines = pem.trim().lines();
    if lines.next()? != "-----BEGIN PRIVATE KEY-----"
        || lines.next_back()? != "-----END PRIVATE KEY-----"
    {
        return None;
    }
    let der = STANDARD.decode(lines.collect::<String>()).ok()?;
    let x25519_pkcs8 = [
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x04, 0x22, 0x04,
        0x20,
    ];
    der.strip_prefix(&x25519_pkcs8)?.try_into().ok()
}

fn registry_id(id: &str) -> bool {
    id.strip_prefix("ins-").is_some_and(|value| {
        value.len() == 32
            && value
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

impl CarrierDelivery {
    pub(super) fn from_env() -> Result<Self, &'static str> {
        let origin_raw = std::env::var("FDAI_CUSTOMER_RELEASE_HUB_ORIGIN")
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_owned())
            .filter(|v| !v.is_empty());
        let has_staged = std::env::var_os("FDAI_STAGED_ENTITLEMENT_CARRIER_FILE").is_some()
            || std::env::var_os("FDAI_RUNTIME_ENTITLEMENT_CARRIER").is_some();

        let connected = if let Some(origin) = origin_raw {
            let uri: Uri = origin
                .parse()
                .map_err(|_| "Invalid customer Release Hub origin.")?;
            if uri.scheme_str() != Some("https")
                || uri.path() != "/"
                || uri.query().is_some()
                || uri
                    .authority()
                    .is_none_or(|authority| authority.as_str().contains('@'))
            {
                return Err("Entitlement delivery requires an independently approved HTTPS origin.");
            }
            let config = deployment_input(
                "FDAI_CUSTOMER_INSTALLATION_REPORT_SCOPE_FILE",
                "FDAI_CUSTOMER_INSTALLATION_SCOPE_JSON",
                2048,
                true,
            )?
            .ok_or("The approved customer installation scope isn't configured.")?;
            let scope: DeliveryScope = serde_json::from_str(&config)
                .map_err(|_| "Invalid approved installation and Azure target scope.")?;
            if scope
                .installation_id
                .as_deref()
                .is_some_and(|id| !registry_id(id))
                || scope.lifecycle_installation_id.is_empty()
                || scope.tenant_id.is_empty()
                || scope.subscription_id.is_empty()
            {
                return Err(
                    "The approved scope must include both installation identities and Azure target.",
                );
            }
            let credential = deployment_input(
                "FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE",
                "FDAI_RUNTIME_INSTALLATION_CREDENTIAL",
                128,
                true,
            )?
            .ok_or("The private installation credential isn't configured.")?;
            let credential = credential.trim();
            if !super::is_hex_binding(credential) {
                return Err("Invalid private installation credential.");
            }
            let mut credential = HeaderValue::from_str(&format!("Bearer {credential}"))
                .map_err(|_| "Invalid private installation credential.")?;
            credential.set_sensitive(true);
            Some(ConnectedDelivery {
                origin,
                scope,
                credential,
            })
        } else if has_staged {
            None
        } else {
            return Err("The independently approved customer Release Hub origin is required.");
        };

        let private = deployment_input(
            "FDAI_CUSTOMER_ENTITLEMENT_RECIPIENT_KEY_FILE",
            "FDAI_RUNTIME_ENTITLEMENT_RECIPIENT_KEY",
            512,
            true,
        )?
        .ok_or("The private entitlement recipient key isn't configured.")?;
        let private_key = parse_private_key(&private)
            .ok_or("The entitlement recipient key must be X25519 PKCS#8 PEM.")?;
        Ok(Self {
            connected,
            private_key,
        })
    }

    #[cfg(test)]
    pub(super) fn from_private_key_for_test(private_key: [u8; 32]) -> Self {
        Self {
            connected: None,
            private_key,
        }
    }

    pub(super) async fn receive(
        &self,
        installation: &str,
        deployment: &str,
    ) -> Result<Option<String>, &'static str> {
        let Some(conn) = &self.connected else {
            return Ok(None);
        };
        let public_key = codec::entitlement_recipient_public_key(&self.private_key);
        let expected = codec::entitlement_recipient(&public_key, installation, deployment)
            .map_err(|_| "Invalid entitlement recipient binding.")?;
        let installation_id = match conn.scope.installation_id.as_deref() {
            Some(id) => id.to_owned(),
            None => {
                let receipt = self.call(Method::GET, INSTALLATION_PATH, None).await?;
                let binding = match receipt.get("installation") {
                    Some(Value::Null) => return Ok(None),
                    Some(binding) if binding.is_object() => binding,
                    _ => return Err("Invalid installed scope receipt from Release Hub."),
                };
                if binding.get("tenant_id").and_then(Value::as_str) != Some(&conn.scope.tenant_id)
                    || binding.get("subscription_id").and_then(Value::as_str)
                        != Some(&conn.scope.subscription_id)
                {
                    return Err(
                        "The enrolled installation does not match the approved Azure target.",
                    );
                }
                binding
                    .get("installation_id")
                    .and_then(Value::as_str)
                    .filter(|id| registry_id(id))
                    .ok_or("Invalid enrolled installation identity.")?
                    .to_owned()
            }
        };
        let recipient = self
            .call(
                Method::POST,
                RECIPIENT_PATH,
                Some(json!({
                    "installation_id": installation_id,
                    "tenant_id": conn.scope.tenant_id,
                    "subscription_id": conn.scope.subscription_id,
                    "installation_binding": installation,
                    "deployment_binding": deployment,
                    "public_key": URL_SAFE_NO_PAD.encode(public_key),
                })),
            )
            .await?;
        if recipient
            .get("recipient_fingerprint")
            .and_then(Value::as_str)
            != Some(expected.fingerprint())
        {
            return Err("The Release Hub didn't confirm the exact entitlement recipient.");
        }

        let result = self.call(Method::GET, DELIVERY_PATH, None).await?;
        match result.get("carrier") {
            Some(Value::Null) => Ok(None),
            Some(Value::String(carrier))
                if (1..=MAX_CARRIER).contains(&carrier.len())
                    && carrier
                        .bytes()
                        .all(|byte| byte.is_ascii_graphic() && byte != b'\\') =>
            {
                Ok(Some(carrier.clone()))
            }
            _ => Err("Invalid opaque entitlement delivery receipt."),
        }
    }

    pub(super) fn open(
        &self,
        carrier: &str,
        installation: &str,
        deployment: &str,
    ) -> Result<String, &'static str> {
        let public_key = codec::entitlement_recipient_public_key(&self.private_key);
        let expected = codec::entitlement_recipient(&public_key, installation, deployment)
            .map_err(|_| "Invalid entitlement recipient binding.")?;
        let token =
            codec::unseal_entitlement_token(carrier.as_bytes(), &expected, &self.private_key)
                .map_err(|_| {
                    "The opaque entitlement isn't authentic for this installation recipient."
                })?;
        String::from_utf8(token)
            .map_err(|_| "The opaque entitlement is not a valid installation grant.")
    }

    pub(super) async fn reserve(&self, carrier: &str) -> Result<(), &'static str> {
        if self.connected.is_none() {
            return Ok(());
        }
        let digest: String = fdai_http_runtime::ring::digest::digest(
            &fdai_http_runtime::ring::digest::SHA256,
            carrier.as_bytes(),
        )
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
        let result = self
            .call(
                Method::POST,
                RESERVATION_PATH,
                Some(json!({"carrier_digest": digest})),
            )
            .await?;
        if result.get("carrier_digest").and_then(Value::as_str) != Some(&digest) {
            return Err("The Release Hub didn't reserve the verified carrier digest.");
        }
        Ok(())
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, &'static str> {
        let conn = self
            .connected
            .as_ref()
            .ok_or("Connected Release Hub origin is not configured for staged-only carrier mode.")?;
        let connector = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_only()
            .enable_http1()
            .build();
        let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(connector);
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", conn.origin))
            .header("authorization", conn.credential.clone())
            .header("accept", "application/json");
        let body = if let Some(value) = body {
            request = request.header("content-type", "application/json");
            serde_json::to_vec(&value).map_err(|_| "Could not encode the recipient request.")?
        } else {
            Vec::new()
        };
        let request = request
            .body(Full::new(Bytes::from(body)))
            .map_err(|_| "Could not prepare the entitlement delivery request.")?;
        let response = client
            .request(request)
            .await
            .map_err(|_| "Could not connect to the approved Release Hub.")?;
        if response.status().as_u16() != 200 {
            return Err(
                "The Release Hub didn't confirm entitlement delivery for this installation.",
            );
        }
        let bytes = Limited::new(response.into_body(), 24_576)
            .collect()
            .await
            .map_err(|_| "Could not read the bounded entitlement delivery response.")?
            .to_bytes();
        serde_json::from_slice(&bytes).map_err(|_| "Invalid entitlement delivery response.")
    }
}
