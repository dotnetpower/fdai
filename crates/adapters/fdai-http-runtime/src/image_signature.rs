// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks the Cosign signature of an FDAI release image before it is installed.
//!
//! The release pipeline signs each image without a stored key: GitHub proves which workflow runs, the
//! Sigstore certificate authority (Fulcio) issues a certificate for ten minutes, and the public log (Rekor)
//! records the signature. This module repeats these checks with the pinned Sigstore keys in
//! `image_signature/sigstore_trust.json`, so it doesn't matter who hands over the signature. When this
//! computer can't reach the registry, `curl` tries with the certificates and the proxy of the computer, and
//! then the Release Hub passes the signature on. It doesn't check the certificate transparency timestamp or the log's inclusion proof.
//!
//! When Sigstore changes these keys or the signature format, the release pipeline fails first: it runs this
//! same check before it publishes a release.

use crate::base64::{engine::general_purpose::STANDARD, Engine as _};
use crate::http_body_util::{BodyExt as _, Full, Limited};
use crate::hyper::body::Bytes;
use crate::ring::{digest, signature};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use rustls::pki_types::{CertificateDer, UnixTime};

/// The workflow that signs the published FDAI releases.
pub const RELEASE_SIGNER: &str =
    "https://github.com/dotnetpower/fdai/.github/workflows/release-hub-publish.yml@refs/heads/main";
/// The first FDAI release with signed images. Earlier releases are installed without this check.
const FIRST_SIGNED_RELEASE: [u64; 3] = [0, 6, 94];
const GITHUB_ISSUER: &str = "https://token.actions.githubusercontent.com";
const BUNDLE_TYPE: &str = "application/vnd.dev.sigstore.bundle";
const SIGN_PREDICATE: &str = "https://sigstore.dev/cosign/sign/v1";
const INTOTO_PAYLOAD: &str = "application/vnd.in-toto+json";
const TRUST: &str = include_str!("image_signature/sigstore_trust.json");
/// Extended key usage 1.3.6.1.5.5.7.3.3 (code signing).
const CODE_SIGNING: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 3, 3];
/// Extension 1.3.6.1.4.1.57264.1.8: who proved the identity to Fulcio.
const ISSUER_EXTENSION: &[u8] = &[0x06, 0x0a, 0x2b, 6, 1, 4, 1, 0x83, 0xbf, 0x30, 1, 8];
const IMAGE_TYPES: &str = "application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";
const VERSION_LABEL: &str = "org.opencontainers.image.version";
const MAX_DOCUMENT_BYTES: usize = 1024 * 1024;
const MAX_SIGNATURES: usize = 10;
const ATTEMPTS: u32 = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 10_000 });
const RETRY_PAUSE: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1_000 });

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureError {
    /// The registry host, or the storage host that it names, did not answer, and why.
    Unreachable(String, String),
    Missing,
    Invalid(String),
}

impl fmt::Display for SignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(host, reason) => {
                write!(f, "'{host}' did not answer, so the signature could not be read ({reason})")
            }
            Self::Missing => f.write_str("the image has no signature"),
            Self::Invalid(reason) => write!(f, "the signature is not valid: {reason}"),
        }
    }
}

fn invalid(reason: impl Into<String>) -> SignatureError {
    SignatureError::Invalid(reason.into())
}

/// `true` for every release that FDAI publishes with signed images. An unreadable version counts as signed.
#[must_use]
pub fn release_must_be_signed(release: &str) -> bool {
    let core = release.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next().unwrap_or_default();
    let numbers: Option<Vec<u64>> = core.split('.').map(|part| part.parse().ok()).collect();
    match numbers.as_deref() {
        Some([major, minor, patch]) => [*major, *minor, *patch] >= FIRST_SIGNED_RELEASE,
        _ => true,
    }
}

/// The workflow whose signature is accepted. A publisher with its own pipeline sets the variable.
#[must_use]
pub fn expected_signer() -> String {
    std::env::var("FDAI_IMAGE_SIGNER_IDENTITY")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| String::from(RELEASE_SIGNER))
}

/// The operator accepted images without a checked signature.
#[must_use]
pub fn unsigned_images_allowed() -> bool {
    std::env::var("FDAI_ALLOW_UNSIGNED_IMAGES")
        .is_ok_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

fn sha256_hex(bytes: &[u8]) -> String {
    digest::digest(&digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

fn text<'a>(document: &'a Value, pointer: &str) -> Result<&'a str, SignatureError> {
    document.pointer(pointer).and_then(Value::as_str).ok_or_else(|| invalid(format!("{pointer} is missing")))
}

fn decoded(document: &Value, pointer: &str) -> Result<Vec<u8>, SignatureError> {
    STANDARD.decode(text(document, pointer)?).map_err(|_| invalid(format!("{pointer} is not Base64")))
}

/// Protobuf JSON writes 64-bit numbers as text.
fn number(document: &Value, pointer: &str) -> Result<u64, SignatureError> {
    let value = document.pointer(pointer);
    value
        .and_then(Value::as_u64)
        .or_else(|| value.and_then(Value::as_str).and_then(|raw| raw.parse().ok()))
        .ok_or_else(|| invalid(format!("{pointer} is missing")))
}

/// The one entry of a list. A second entry would make it unclear what was checked.
fn only<'a>(document: &'a Value, pointer: &str) -> Result<&'a Value, SignatureError> {
    match document.pointer(pointer).and_then(Value::as_array).map(Vec::as_slice) {
        Some([one]) => Ok(one),
        _ => Err(invalid(format!("{pointer} must have exactly one entry"))),
    }
}

/// Checks that `bundle` is the signature of `signer` for the image `image_digest` (`sha256:...`).
pub fn verify_bundle(bundle: &[u8], image_digest: &str, signer: &str) -> Result<(), SignatureError> {
    let trust: Value = serde_json::from_str(TRUST).map_err(|_| invalid("the pinned Sigstore keys are unreadable"))?;
    let bundle: Value = serde_json::from_slice(bundle).map_err(|_| invalid("the bundle is not JSON"))?;
    let entry = only(&bundle, "/verificationMaterial/tlogEntries")?;
    let signed = only(&bundle, "/dsseEnvelope/signatures")?;
    let certificate = decoded(&bundle, "/verificationMaterial/certificate/rawBytes")?;
    let payload = decoded(&bundle, "/dsseEnvelope/payload")?;
    let signature_text = text(signed, "/sig")?;
    let signature_bytes = decoded(signed, "/sig")?;

    // 1. The public log recorded this signature, and says when.
    let signed_at = number(entry, "/integratedTime")?;
    let body_text = text(entry, "/canonicalizedBody")?;
    let log_id = decoded(entry, "/logId/keyId")?;
    if log_id != decoded(&trust, "/rekor_log_id")? {
        return Err(invalid("the signature is in a log that FDAI doesn't know"));
    }
    let log_id: String = log_id.iter().map(|byte| format!("{byte:02x}")).collect();
    let promise = format!(
        "{{\"body\":\"{body_text}\",\"integratedTime\":{signed_at},\"logID\":\"{log_id}\",\"logIndex\":{}}}",
        number(entry, "/logIndex")?
    );
    let rekor = decoded(&trust, "/rekor_public_key")?;
    // The key is the last 65 bytes of this fixed-size P-256 public key document.
    let point = rekor.get(rekor.len().saturating_sub(65)..).unwrap_or_default();
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, point)
        .verify(promise.as_bytes(), &decoded(entry, "/inclusionPromise/signedEntryTimestamp")?)
        .map_err(|_| invalid("the public log did not sign this entry"))?;

    // 2. The log entry is about this signature, this certificate and this content.
    let body: Value = serde_json::from_slice(&decoded(entry, "/canonicalizedBody")?)
        .map_err(|_| invalid("the log entry is not JSON"))?;
    let logged = only(&body, "/spec/signatures")?;
    let logged_certificate = String::from_utf8(decoded(logged, "/verifier")?).unwrap_or_default();
    let logged_certificate: String =
        logged_certificate.lines().filter(|line| !line.starts_with("-----")).map(str::trim).collect();
    if text(&body, "/kind")? != "dsse"
        || text(logged, "/signature")? != signature_text
        || text(&body, "/spec/payloadHash/algorithm")? != "sha256"
        || text(&body, "/spec/payloadHash/value")? != sha256_hex(&payload)
        || logged_certificate != STANDARD.encode(&certificate)
    {
        return Err(invalid("the public log entry is about another signature"));
    }

    // 3. Fulcio issued the certificate, and it was valid when the log recorded the signature.
    let root = CertificateDer::from(decoded(&trust, "/fulcio_root")?);
    let anchor = webpki::anchor_from_trusted_cert(&root).map_err(|_| invalid("the pinned root is unreadable"))?;
    let intermediate = CertificateDer::from(decoded(&trust, "/fulcio_intermediate")?);
    let leaf_der = CertificateDer::from(certificate.as_slice());
    let leaf = webpki::EndEntityCert::try_from(&leaf_der).map_err(|_| invalid("the certificate is unreadable"))?;
    leaf.verify_for_usage(
        &[webpki::ring::ECDSA_P384_SHA384, webpki::ring::ECDSA_P256_SHA256],
        &[anchor],
        &[intermediate],
        UnixTime::since_unix_epoch(Duration::from_secs(signed_at)),
        webpki::KeyUsage::required(CODE_SIGNING),
        None,
        None,
    )
    .map_err(|error| invalid(format!("the certificate is not from Sigstore or had expired ({error})")))?;

    // 4. The certificate names the expected workflow, and GitHub proved it.
    let names: Vec<&str> = leaf.valid_uri_names().collect();
    if names != [signer] {
        return Err(invalid(format!("it was made by '{}', not by '{signer}'", names.join(", "))));
    }
    if !issued_through(&certificate, GITHUB_ISSUER) {
        return Err(invalid("GitHub did not prove the signer"));
    }

    // 5. The certificate's key signed the content, and the content names this image.
    let payload_type = text(&bundle, "/dsseEnvelope/payloadType")?;
    if payload_type != INTOTO_PAYLOAD {
        return Err(invalid("the signed content has an unknown type"));
    }
    let mut message = format!("DSSEv1 {} {payload_type} {} ", payload_type.len(), payload.len()).into_bytes();
    message.extend_from_slice(&payload);
    leaf.verify_signature(webpki::ring::ECDSA_P256_SHA256, &message, &signature_bytes)
        .map_err(|_| invalid("the content was changed after it was signed"))?;
    let statement: Value =
        serde_json::from_slice(&payload).map_err(|_| invalid("the signed content is not JSON"))?;
    let names_image = statement.get("subject").and_then(Value::as_array).is_some_and(|subjects| {
        subjects.iter().any(|subject| {
            subject.pointer("/digest/sha256").and_then(Value::as_str) == image_digest.strip_prefix("sha256:")
        })
    });
    if text(&statement, "/predicateType")? != SIGN_PREDICATE || !names_image {
        return Err(invalid("it belongs to another image"));
    }
    Ok(())
}

/// Looks for the exact encoding of the issuer extension. Fulcio writes it, and the certificate chain and the
/// signer name are checked before this, so nobody else can place these bytes in the certificate.
fn issued_through(certificate: &[u8], issuer: &str) -> bool {
    let Ok(length) = u8::try_from(issuer.len()) else { return false };
    let mut wanted = ISSUER_EXTENSION.to_vec();
    wanted.extend_from_slice(&[0x04, length.saturating_add(2), 0x0c, length]);
    wanted.extend_from_slice(issuer.as_bytes());
    length < 126 && certificate.windows(wanted.len()).any(|window| window == wanted)
}

struct Answer {
    status: u16,
    headers: crate::hyper::HeaderMap,
    body: Vec<u8>,
}

/// Reads one registry without signing in, as Azure does when it copies a published image.
struct Registry {
    client: crate::hyper_util::client::legacy::Client<crate::ServiceHttpConnector, Full<Bytes>>,
    host: String,
    /// `curl` got an answer where the built-in client got none, so the next reads start with it.
    through_curl: AtomicBool,
}

/// The innermost reason of an error, such as a refused connection or an unknown certificate.
fn root_cause(error: &dyn std::error::Error) -> String {
    let mut cause = error;
    while let Some(inner) = cause.source() {
        cause = inner;
    }
    cause.to_string()
}

/// Reads one address with `curl`. It trusts the certificates that the computer trusts and uses its proxy, as
/// the Azure CLI does. The built-in client does neither. `None` means that there is no usable `curl`.
async fn get_with_curl(url: &str, accept: &str, token: Option<&str>) -> Option<Result<Answer, String>> {
    use crate::tokio::io::AsyncWriteExt as _;
    use std::process::Stdio;
    if [url, accept, token.unwrap_or_default()].iter().any(|value| value.contains(['"', '\\', '\n', '\r'])) {
        return None;
    }
    let mut child = crate::tokio::process::Command::new("curl")
        .args(["-q", "-sS", "--proto", "=http,https", "--max-time", "20"])
        .args(["--connect-timeout", &CONNECT_TIMEOUT.as_secs_f32().to_string()])
        .args(["--max-filesize", &MAX_DOCUMENT_BYTES.to_string(), "-w", "\n%{http_code} %{redirect_url}", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    // The address and the token go through standard input, so other users can't read them from the process list.
    let mut config = format!("url = \"{url}\"\nheader = \"accept: {accept}\"\nuser-agent = \"fdai\"\n");
    if let Some(token) = token {
        config.push_str(&format!("header = \"authorization: Bearer {token}\"\n"));
    }
    child.stdin.take()?.write_all(config.as_bytes()).await.ok()?;
    let output = child.wait_with_output().await.ok()?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Some(Err(message.lines().next().unwrap_or("curl failed").trim().to_owned()));
    }
    let end = output.stdout.iter().rposition(|byte| *byte == b'\n')?;
    let summary = String::from_utf8_lossy(output.stdout.get(end + 1..)?).into_owned();
    let (status, location) = summary.split_once(' ')?;
    let mut headers = crate::hyper::HeaderMap::new();
    if let Ok(location) = location.trim().parse() {
        headers.insert("location", location);
    }
    let body = output.stdout.get(..end)?.to_vec();
    Some(Ok(Answer { status: status.parse().ok()?, headers, body }))
}

impl Registry {
    fn new(host: &str) -> Self {
        Self { client: crate::build_service_http_client(CONNECT_TIMEOUT, 4, Duration::from_secs(30)), host: host.to_owned(), through_curl: AtomicBool::new(false) }
    }

    fn base(&self) -> String {
        let plain = format!("http://{}", self.host);
        // Plain HTTP only on this machine, for tests.
        if fdai_contracts::loopback::is_loopback_http_url(&plain) { plain } else { format!("https://{}", self.host) }
    }

    async fn get_once(&self, url: &str, accept: &str, token: Option<&str>) -> Result<Answer, SignatureError> {
        let direct = if self.through_curl.load(Ordering::Relaxed) {
            None
        } else {
            match self.get_direct(url, accept, token).await {
                Err(SignatureError::Unreachable(host, reason)) => Some((host, reason)),
                answer => return answer,
            }
        };
        match (get_with_curl(url, accept, token).await, direct) {
            (Some(Ok(answer)), _) => {
                self.through_curl.store(true, Ordering::Relaxed);
                Ok(answer)
            }
            (Some(Err(reason)), _) => Err(SignatureError::Unreachable(host_of(url).to_owned(), reason)),
            (None, Some((host, reason))) => Err(SignatureError::Unreachable(host, reason)),
            (None, None) => self.get_direct(url, accept, token).await,
        }
    }

    async fn get_direct(&self, url: &str, accept: &str, token: Option<&str>) -> Result<Answer, SignatureError> {
        let unreachable = |reason: String| SignatureError::Unreachable(host_of(url).to_owned(), reason);
        if !url.starts_with("https://") && !fdai_contracts::loopback::is_loopback_http_url(url) {
            return Err(invalid("the registry names an address without HTTPS"));
        }
        let mut request = crate::hyper::Request::builder().uri(url).header("accept", accept).header("user-agent", "fdai");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let request = request.body(Full::new(Bytes::new())).map_err(|_| invalid("the registry address is not valid"))?;
        let read = async {
            let response = self.client.request(request).await.map_err(|error| unreachable(root_cause(&error)))?;
            let (status, headers) = (response.status().as_u16(), response.headers().clone());
            let body = Limited::new(response.into_body(), MAX_DOCUMENT_BYTES).collect().await;
            let body = body.map_err(|error| unreachable(error.to_string()))?.to_bytes().to_vec();
            Ok(Answer { status, headers, body })
        };
        crate::tokio::time::timeout(Duration::from_secs(20), read).await.unwrap_or_else(|_| Err(unreachable(String::from("no answer in 20 seconds"))))
    }

    async fn get(&self, url: &str, accept: &str, token: Option<&str>) -> Result<Answer, SignatureError> {
        let mut attempt = 1;
        loop {
            let started = std::time::Instant::now();
            let answer = self.get_once(url, accept, token).await;
            let again = match &answer {
                Ok(answer) => answer.status == 429 || answer.status >= 500,
                // A firewall that drops everything stays silent the next time as well.
                Err(error) => matches!(error, SignatureError::Unreachable(..)) && started.elapsed() < CONNECT_TIMEOUT,
            };
            if !again || attempt == ATTEMPTS {
                return answer;
            }
            crate::tokio::time::sleep(RETRY_PAUSE * attempt).await;
            attempt += 1;
        }
    }

    async fn token(&self, repository: &str) -> Result<Option<String>, SignatureError> {
        let url = format!("{}/oauth2/token?service={}&scope=repository:{repository}:pull", self.base(), self.host);
        let answer = self.get(&url, "application/json", None).await?;
        let document: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
        Ok(document.get("access_token").and_then(Value::as_str).filter(|_| answer.status == 200).map(str::to_owned))
    }

    /// A document that must have the digest `digest`. The registry may send a blob to its storage host.
    async fn document(&self, url: &str, accept: &str, token: Option<&str>, digest: &str) -> Result<Vec<u8>, SignatureError> {
        let mut answer = self.get(url, accept, token).await?;
        if matches!(answer.status, 301 | 302 | 303 | 307 | 308) {
            let target = answer.headers.get("location").and_then(|value| value.to_str().ok()).unwrap_or_default().to_owned();
            answer = self.get(&target, accept, None).await?;
        }
        match answer.status {
            200 => {}
            404 => return Err(invalid("the registry doesn't have the signature that it lists")),
            status => return Err(SignatureError::Unreachable(host_of(url).to_owned(), format!("HTTP {status}"))),
        }
        if digest.strip_prefix("sha256:") != Some(sha256_hex(&answer.body).as_str()) {
            return Err(invalid("the registry returned another document"));
        }
        Ok(answer.body)
    }

    async fn check(&self, repository: &str, image: &str, signer: &str) -> Result<String, SignatureError> {
        let token = self.token(repository).await?;
        self.check_with(token.as_deref(), repository, image, signer).await
    }

    async fn check_with(&self, token: Option<&str>, repository: &str, image: &str, signer: &str) -> Result<String, SignatureError> {
        let mut result = SignatureError::Missing;
        for digest in self.attached(repository, image, token).await? {
            let documents = self.documents(repository, token, &digest).await;
            match documents.and_then(|found| verify_bundle(&found.bundle, image, signer)) {
                Ok(()) => return Ok(digest),
                Err(error) => result = error,
            }
        }
        Err(result)
    }

    /// The digests of the signatures that are attached to the image.
    async fn attached(&self, repository: &str, image: &str, token: Option<&str>) -> Result<Vec<String>, SignatureError> {
        let base = format!("{}/v2/{repository}", self.base());
        let answer = self.get(&format!("{base}/referrers/{image}"), "application/vnd.oci.image.index.v1+json", token).await?;
        match answer.status {
            200 => {}
            404 => return Err(SignatureError::Missing),
            status => return Err(SignatureError::Unreachable(self.host.clone(), format!("HTTP {status}"))),
        }
        // A proxy that blocks the registry may answer with a page of its own.
        let index: Value = serde_json::from_slice(&answer.body)
            .map_err(|_| SignatureError::Unreachable(self.host.clone(), String::from("the answer is not from a registry")))?;
        let attached = index.get("manifests").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(attached
            .iter()
            .filter(|item| item.get("artifactType").and_then(Value::as_str).is_some_and(|kind| kind.starts_with(BUNDLE_TYPE)))
            .filter_map(|item| item.get("digest").and_then(Value::as_str))
            .filter(|digest| is_digest(digest))
            .take(MAX_SIGNATURES)
            .map(str::to_owned)
            .collect())
    }

    async fn documents(&self, repository: &str, token: Option<&str>, digest: &str) -> Result<SignatureDocuments, SignatureError> {
        let base = format!("{}/v2/{repository}", self.base());
        let accept = "application/vnd.oci.image.manifest.v1+json";
        let manifest = self.document(&format!("{base}/manifests/{digest}"), accept, token, digest).await?;
        let blob = content_digest(&manifest)?;
        let bundle = self.document(&format!("{base}/blobs/{blob}"), "*/*", token, &blob).await?;
        Ok(SignatureDocuments { manifest, bundle })
    }
}

/// One signature as the registry stores it: the manifest that gives it its digest, and its content.
struct SignatureDocuments {
    manifest: Vec<u8>,
    bundle: Vec<u8>,
}

/// The digest of the one document that a signature manifest names.
fn content_digest(manifest: &[u8]) -> Result<String, SignatureError> {
    let manifest: Value = serde_json::from_slice(manifest).map_err(|_| invalid("its manifest is not JSON"))?;
    let blob = text(only(&manifest, "/layers")?, "/digest")?;
    if !is_digest(blob) {
        return Err(invalid("its content has no SHA-256 digest"));
    }
    Ok(blob.to_owned())
}

fn host_of(url: &str) -> &str {
    url.split("://").nth(1).and_then(|rest| rest.split(['/', '?']).next()).unwrap_or_default()
}

/// Where a Release Hub passes on the signatures of the images that it publishes.
pub const RELAY_PATH: &str = "/v1/catalog/image-signatures/";

/// The signatures of one image, as a Release Hub passes them on. The Hub doesn't judge them: the computer
/// that asked checks each one with the pinned keys.
pub async fn relay_signatures(registry: &str, repository: &str, image: &str) -> Result<Value, SignatureError> {
    if !is_plain_name(registry, b":") || !is_plain_name(repository, b"/_") || !is_digest(image) {
        return Err(invalid("the image reference is not valid"));
    }
    let source = Registry::new(registry);
    let token = source.token(repository).await?;
    let token = token.as_deref();
    let mut signatures = Vec::new();
    // "No signature" is an answer that the caller must see, not a failed read.
    let attached = match source.attached(repository, image, token).await {
        Err(SignatureError::Missing) => Vec::new(),
        attached => attached?,
    };
    for digest in attached {
        let found = source.documents(repository, token, &digest).await?;
        signatures.push(serde_json::json!({
            "manifest": STANDARD.encode(found.manifest),
            "bundle": STANDARD.encode(found.bundle),
        }));
    }
    Ok(serde_json::json!({"signatures": signatures}))
}

/// Checks the image with the signatures that the Release Hub `hub` passes on. The answer proves itself: the
/// digests must match, and the content must have the signature of `signer` for this image.
async fn check_through_hub(hub: &str, repository: &str, image: &str, signer: &str) -> Result<String, SignatureError> {
    let source = Registry::new(host_of(hub));
    let answer = source.get(&format!("{hub}{RELAY_PATH}{repository}/{image}"), "application/json", None).await?;
    if answer.status != 200 {
        return Err(SignatureError::Unreachable(host_of(hub).to_owned(), format!("HTTP {}", answer.status)));
    }
    let document: Value = serde_json::from_slice(&answer.body)
        .map_err(|_| SignatureError::Unreachable(host_of(hub).to_owned(), String::from("the answer is not JSON")))?;
    let mut result = SignatureError::Missing;
    for item in document.get("signatures").and_then(Value::as_array).into_iter().flatten().take(MAX_SIGNATURES) {
        let checked = decoded(item, "/manifest").and_then(|manifest| {
            let bundle = decoded(item, "/bundle")?;
            if content_digest(&manifest)?.strip_prefix("sha256:") != Some(sha256_hex(&bundle).as_str()) {
                return Err(invalid("the Release Hub returned another document"));
            }
            verify_bundle(&bundle, image, signer)?;
            Ok(format!("sha256:{}", sha256_hex(&manifest)))
        });
        match checked {
            Ok(digest) => return Ok(digest),
            Err(error) => result = error,
        }
    }
    Err(result)
}

/// The Release Hub of this installation, when it can be asked.
fn release_hub() -> Option<String> {
    let hub = std::env::var("FDAI_RELEASE_HUB_URL").ok()?.trim().trim_end_matches('/').to_owned();
    fdai_contracts::loopback::is_https_or_loopback_http_url(&hub).then_some(hub)
}

fn is_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64 && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn is_plain_name(value: &str, extra: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-') || extra.contains(&byte))
}

/// Checks every image (`repository`, `sha256:...`) in `registry`, and returns the digest of each image's
/// signature by image digest. The caller copies these signatures with the images.
///
/// An image that was refused comes before one whose signature could not be read, because a caller may go on
/// after the second.
pub async fn verify_images(
    registry: &str,
    images: &[(String, String)],
    signer: &str,
) -> Result<BTreeMap<String, String>, (String, SignatureError)> {
    verify_images_with(registry, release_hub().as_deref(), images, signer).await
}

async fn verify_images_with(
    registry: &str,
    hub: Option<&str>,
    images: &[(String, String)],
    signer: &str,
) -> Result<BTreeMap<String, String>, (String, SignatureError)> {
    let source = Registry::new(registry);
    let checks = images.iter().map(|(repository, digest)| {
        let source = &source;
        async move {
            let result = if !is_plain_name(registry, b":") || !is_plain_name(repository, b"/_") || !is_digest(digest) {
                Err(invalid("the image reference is not valid"))
            } else {
                match (source.check(repository, digest, signer).await, hub) {
                    (Err(SignatureError::Unreachable(host, reason)), Some(hub)) => {
                        match check_through_hub(hub, repository, digest, signer).await {
                            // Name the registry: an older Release Hub doesn't pass signatures on.
                            Err(SignatureError::Unreachable(..)) => Err(SignatureError::Unreachable(host, reason)),
                            result => result,
                        }
                    }
                    (result, _) => result,
                }
            };
            result.map(|signature| (digest.clone(), signature)).map_err(|error| (format!("{registry}/{repository}@{digest}"), error))
        }
    });
    let mut results = crate::futures_util::future::join_all(checks).await;
    if let Some(refused) =
        results.iter().position(|result| matches!(result, Err((_, SignatureError::Missing | SignatureError::Invalid(_)))))
    {
        results.swap(0, refused);
    }
    results.into_iter().collect()
}

/// `0.7.24` as numbers. A build that has no version says `0.0.0-ci`, which is none.
#[must_use]
pub fn release_version(text: &str) -> Option<[u64; 3]> {
    let is_number = |part: &str| (1..=9).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    let numbers: Option<Vec<u64>> = text.split('.').map(|part| part.parse().ok().filter(|_| is_number(part))).collect();
    <[u64; 3]>::try_from(numbers?).ok().filter(|version| *version != [0; 3])
}

/// The version that a signed image in an own registry states about itself, or `None` when it states none.
/// The signature covers the digest, and the digest covers the statement. `image` is a digest or a tag. A tag
/// can be moved, so it has to say the same as the image behind it. `token` is the right
/// to read `repository`, from `registry_image::pull_token`.
pub async fn signed_version(
    (registry, repository, image): (&str, &str, &str),
    token: &str,
    signer: &str,
) -> Result<Option<[u64; 3]>, SignatureError> {
    if !is_plain_name(registry, b":") || !is_plain_name(repository, b"/_") || !(is_digest(image) || is_plain_name(image, b"_")) {
        return Err(invalid("the image reference is not valid"));
    }
    let source = Registry::new(registry);
    let base = format!("{}/v2/{repository}", source.base());
    let answer = source.get(&format!("{base}/manifests/{image}"), IMAGE_TYPES, Some(token)).await?;
    match answer.status {
        200 => {}
        404 => return Err(SignatureError::Missing),
        status => return Err(SignatureError::Unreachable(registry.to_owned(), format!("HTTP {status}"))),
    }
    let digest = format!("sha256:{}", sha256_hex(&answer.body));
    if is_digest(image) && image != digest {
        return Err(invalid("the registry returned another document"));
    }
    source.check_with(Some(token), repository, &digest, signer).await?;
    let manifest: Value = serde_json::from_slice(&answer.body).map_err(|_| invalid("the image manifest is not JSON"))?;
    // A list of images for several platforms has no settings of its own.
    let Some(settings) = manifest.pointer("/config/digest").and_then(Value::as_str).filter(|digest| is_digest(digest)) else {
        return Ok(None);
    };
    let settings = source.document(&format!("{base}/blobs/{settings}"), "*/*", Some(token), settings).await?;
    let settings: Value = serde_json::from_slice(&settings).map_err(|_| invalid("the image settings are not JSON"))?;
    let stated = settings.pointer("/config/Labels").and_then(|labels| labels.get(VERSION_LABEL)).and_then(Value::as_str);
    Ok(stated.filter(|stated| is_digest(image) || *stated == image).and_then(release_version))
}

/// Checks the signatures of release images (`repository@sha256:...`) at the registry that they come from.
/// The result has the digest of each signature by image digest.
pub async fn check_release_images(release: &str, registry: &str, images: &[String]) -> Result<Value, String> {
    if !release_must_be_signed(release) {
        return Ok(serde_json::json!({"status": "not-signed", "signatures": {}}));
    }
    let images: Vec<(String, String)> = images
        .iter()
        .map(|image| image.split_once('@').map(|(name, digest)| (name.to_owned(), digest.to_owned())))
        .collect::<Option<_>>()
        .ok_or("Each image must be written as repository@sha256:digest.")?;
    match verify_images(registry, &images, &expected_signer()).await {
        Ok(signatures) => Ok(serde_json::json!({"status": "verified", "signatures": signatures})),
        Err((image, SignatureError::Unreachable(host, reason))) => Err(format!(
            "Could not read the signature of {image}: '{host}' did not answer ({reason}). To have it checked, allow HTTPS to this address from this machine."
        )),
        Err((image, error)) => Err(format!("{image} was refused: {error}.")),
    }
}

/// The `verify-image-signatures` command of `fdai-hub` and `fdai-agent`. The installer and the updater run it
/// before they copy an image, and the release pipeline before it publishes a release. Returns the exit code.
pub async fn run_check_command(program: &str, arguments: &[String]) -> i32 {
    let [release, registry, images @ ..] = arguments else {
        eprintln!("Usage: {program} verify-image-signatures <release> <registry> <repository@sha256:digest>...");
        return 2;
    };
    match check_release_images(release, registry, images).await {
        Ok(result) => {
            println!("{result}");
            0
        }
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

#[cfg(test)]
#[path = "image_signature/tests.rs"]
mod tests;
