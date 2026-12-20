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
pub(super) const MAX_CARRIER: usize = 16_384;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeliveryScope {
    installation_id: String,
    tenant_id: String,
    subscription_id: String,
    lifecycle_installation_id: String,
}

pub(super) struct CarrierDelivery {
    origin: String,
    scope: DeliveryScope,
    credential: HeaderValue,
    private_key: [u8; 32],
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

fn configured_file(name: &str, max: u64, private: bool) -> Result<String, &'static str> {
    let path =
        std::env::var_os(name).ok_or("A required entitlement delivery input isn't configured.")?;
    flat_file(Path::new(&path), max, private)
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

impl CarrierDelivery {
    pub(super) fn from_env() -> Result<Self, &'static str> {
        let origin = std::env::var("FDAI_CUSTOMER_RELEASE_HUB_ORIGIN")
            .map_err(|_| "The independently approved customer Release Hub origin is required.")?;
        let origin = origin.trim_end_matches('/').to_owned();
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
        let config = configured_file("FDAI_CUSTOMER_INSTALLATION_REPORT_SCOPE_FILE", 2048, true)?;
        let scope: DeliveryScope = serde_json::from_str(&config)
            .map_err(|_| "Invalid approved installation and Azure target scope.")?;
        if !scope
            .installation_id
            .strip_prefix("ins-")
            .is_some_and(|id| id.len() == 32)
            || scope.lifecycle_installation_id.is_empty()
            || scope.tenant_id.is_empty()
            || scope.subscription_id.is_empty()
        {
            return Err(
                "The approved scope must include both installation identities and Azure target.",
            );
        }
        let credential = configured_file("FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE", 128, true)?;
        let credential = credential.trim();
        if !super::is_hex_binding(credential) {
            return Err("Invalid private installation credential.");
        }
        let mut credential = HeaderValue::from_str(&format!("Bearer {credential}"))
            .map_err(|_| "Invalid private installation credential.")?;
        credential.set_sensitive(true);
        let private = configured_file("FDAI_CUSTOMER_ENTITLEMENT_RECIPIENT_KEY_FILE", 512, true)?;
        let private_key = parse_private_key(&private)
            .ok_or("The entitlement recipient key must be X25519 PKCS#8 PEM.")?;
        Ok(Self {
            origin,
            scope,
            credential,
            private_key,
        })
    }

    pub(super) async fn receive(
        &self,
        installation: &str,
        deployment: &str,
    ) -> Result<Option<String>, &'static str> {
        let public_key = codec::entitlement_recipient_public_key(&self.private_key);
        let expected = codec::entitlement_recipient(&public_key, installation, deployment)
            .map_err(|_| "Invalid entitlement recipient binding.")?;
        let recipient = self
            .call(
                Method::POST,
                RECIPIENT_PATH,
                Some(json!({
                    "installation_id": self.scope.installation_id,
                    "tenant_id": self.scope.tenant_id,
                    "subscription_id": self.scope.subscription_id,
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
        let connector = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_only()
            .enable_http1()
            .build();
        let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(connector);
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.origin))
            .header("authorization", self.credential.clone())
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
