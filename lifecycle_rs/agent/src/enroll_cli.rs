//! Real Pure-Rust `fdai-agent enroll` CLI subcommand.
//!
//! Generates (or loads) an Ed25519 installation keypair, signs a canonical JSON enrollment
//! request inside the installation boundary, prints the out-of-band `installation_key_id`,
//! and submits `POST /v1/installations/{installation_id}/enrollment-request` to Lifecycle Hub.

use crate::azure_auth::default_hub_token_provider;
use fdai_http_runtime::axum::body::Bytes;
use fdai_http_runtime::base64::engine::general_purpose::STANDARD as B64;
use fdai_http_runtime::base64::Engine as _;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::Request as HyperRequest;
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::ring::rand::SystemRandom;
use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};
use fdai_http_runtime::serde_json::{self, json};
use std::path::PathBuf;
use std::time::Duration;

const MAX_RESPONSE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnrollArgs {
    pub hub_url: String,
    pub installation_id: String,
    pub channel: String,
    pub region: String,
    pub version_range: String,
    pub console_url: Option<String>,
    pub hub_api_resource: Option<String>,
    pub key_file: Option<PathBuf>,
    pub dry_run: bool,
}

#[derive(Clone, Debug)]
pub struct SignedEnrollmentEnvelope {
    pub installation_id: String,
    pub installation_key_id: String,
    pub public_key_b64: String,
    pub signed_payload_b64: String,
    pub proof_b64: String,
    pub target_url: String,
}

pub fn print_enroll_help() {
    println!(
        "fdai-agent enroll {}\n\n\
         Usage:\n  \
         fdai-agent enroll --hub-url <url> --installation-id <id> \\\n    \
         [--channel DEV|RELEASE_CANDIDATE|RELEASE] [--region <azure-region>] \\\n    \
         [--version-range <semver>] [--key-file <pkcs8-path>] [--dry-run]\n",
        env!("CARGO_PKG_VERSION")
    );
}

fn validate_hub_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(String::from("--hub-url is required"));
    }
    let allowed_scheme = trimmed.starts_with("https://")
        || trimmed.starts_with("http://127.0.0.1")
        || trimmed.starts_with("http://localhost")
        || trimmed.starts_with("http://[::1]");
    if !allowed_scheme {
        return Err(format!(
            "non-loopback --hub-url must use https:// (got: {trimmed})"
        ));
    }
    if trimmed
        .bytes()
        .any(|b| b <= 0x20 || b == 0x7f || matches!(b, b'?' | b'#' | b'@'))
    {
        return Err(format!("invalid characters in --hub-url: {trimmed}"));
    }
    Ok(trimmed.to_string())
}

fn validate_installation_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 90 {
        return Err(String::from(
            "--installation-id must be 1..90 ASCII slug characters",
        ));
    }
    let mut chars = trimmed.bytes();
    let first_ok = chars
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric());
    let rest_ok = chars
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !first_ok || !rest_ok {
        return Err(format!("invalid --installation-id: {trimmed}"));
    }
    Ok(trimmed.to_string())
}

fn validate_channel(raw: &str) -> Result<String, String> {
    let upper = raw.trim().to_ascii_uppercase();
    match upper.as_str() {
        "DEV" | "RELEASE_CANDIDATE" | "RELEASE" => Ok(upper),
        _ => Err(format!(
            "--channel must be DEV, RELEASE_CANDIDATE, or RELEASE (got: {raw})"
        )),
    }
}

fn validate_region(raw: &str) -> Result<String, String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.len() < 3
        || lower.len() > 40
        || !lower.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    {
        return Err(format!(
            "--region must be a lowercase Azure region slug (got: {raw})"
        ));
    }
    Ok(lower)
}

pub fn parse_enroll_args(args: &[String]) -> Result<EnrollArgs, String> {
    let mut hub_url = String::new();
    let mut installation_id = String::new();
    let mut channel = String::from("RELEASE_CANDIDATE");
    let mut region = String::from("koreacentral");
    let mut version_range = String::from("*");
    let mut console_url: Option<String> = None;
    let mut hub_api_resource: Option<String> = std::env::var("FDAI_AGENT_HUB_API_RESOURCE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let mut key_file: Option<PathBuf> = None;
    let mut dry_run = false;

    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--hub-url" if idx + 1 < args.len() => {
                hub_url = args[idx + 1].clone();
                idx += 2;
            }
            "--installation-id" if idx + 1 < args.len() => {
                installation_id = args[idx + 1].clone();
                idx += 2;
            }
            "--channel" if idx + 1 < args.len() => {
                channel = args[idx + 1].clone();
                idx += 2;
            }
            "--region" if idx + 1 < args.len() => {
                region = args[idx + 1].clone();
                idx += 2;
            }
            "--version-range" if idx + 1 < args.len() => {
                version_range = args[idx + 1].clone();
                idx += 2;
            }
            "--console-url" if idx + 1 < args.len() => {
                console_url = Some(args[idx + 1].trim().trim_end_matches('/').to_string());
                idx += 2;
            }
            "--hub-api-resource" if idx + 1 < args.len() => {
                hub_api_resource = Some(args[idx + 1].trim().to_string());
                idx += 2;
            }
            "--key-file" if idx + 1 < args.len() => {
                key_file = Some(PathBuf::from(&args[idx + 1]));
                idx += 2;
            }
            "--dry-run" => {
                dry_run = true;
                idx += 1;
            }
            flag @ ("--hub-url" | "--installation-id" | "--channel" | "--region"
            | "--version-range" | "--console-url" | "--hub-api-resource" | "--key-file") => {
                return Err(format!("missing value for {flag}"));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if let Some(ref curl) = console_url {
        let valid_scheme = curl.starts_with("https://")
            || curl.starts_with("http://127.0.0.1")
            || curl.starts_with("http://localhost");
        if !valid_scheme {
            return Err(format!("--console-url must use https:// (got: {curl})"));
        }
    }

    Ok(EnrollArgs {
        hub_url: validate_hub_url(&hub_url)?,
        installation_id: validate_installation_id(&installation_id)?,
        channel: validate_channel(&channel)?,
        region: validate_region(&region)?,
        version_range: if version_range.trim().is_empty() {
            String::from("*")
        } else {
            version_range.trim().to_string()
        },
        console_url,
        hub_api_resource: hub_api_resource.filter(|s| !s.is_empty()),
        key_file,
        dry_run,
    })
}

fn sha256_prefix16(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut hex = String::with_capacity(16);
    for b in &d.as_ref()[..8] {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

fn load_or_generate_keypair(key_file: Option<&PathBuf>) -> Result<Ed25519KeyPair, String> {
    if let Some(path) = key_file {
        if path.exists() {
            let pkcs8 = std::fs::read(path)
                .map_err(|e| format!("failed to read --key-file {}: {e}", path.display()))?;
            return Ed25519KeyPair::from_pkcs8(&pkcs8)
                .map_err(|_| format!("invalid Ed25519 PKCS#8 key in {}", path.display()));
        }
    }
    let rng = SystemRandom::new();
    let doc = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| String::from("failed to generate Ed25519 keypair"))?;
    if let Some(path) = key_file {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create key directory {}: {e}", parent.display()))?;
        }
        std::fs::write(path, doc.as_ref())
            .map_err(|e| format!("failed to write --key-file {}: {e}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    Ed25519KeyPair::from_pkcs8(doc.as_ref())
        .map_err(|_| String::from("failed to load generated Ed25519 keypair"))
}

pub fn build_signed_enrollment(args: &EnrollArgs) -> Result<SignedEnrollmentEnvelope, String> {
    let keypair = load_or_generate_keypair(args.key_file.as_ref())?;
    let pub_bytes = keypair.public_key().as_ref();
    let installation_key_id = sha256_prefix16(pub_bytes);
    let public_key_b64 = B64.encode(pub_bytes);
    let mut payload = json!({
        "installation_id": args.installation_id,
        "installation_key_id": installation_key_id,
        "public_key_b64": public_key_b64,
        "channel": args.channel,
        "region": args.region,
        "version_range": args.version_range,
        "schema_revision": 1,
    });
    if let Some(ref curl) = args.console_url {
        payload["console_url"] = json!(curl);
    }
    let payload_bytes = serde_json::to_vec(&payload)
        .map_err(|e| format!("failed to serialize enrollment payload: {e}"))?;
    let sig = keypair.sign(&payload_bytes);
    let signed_payload_b64 = B64.encode(&payload_bytes);
    let proof_b64 = B64.encode(sig.as_ref());
    let target_url = format!(
        "{}/v1/installations/{}/enrollment-request",
        args.hub_url, args.installation_id
    );
    Ok(SignedEnrollmentEnvelope {
        installation_id: args.installation_id.clone(),
        installation_key_id,
        public_key_b64,
        signed_payload_b64,
        proof_b64,
        target_url,
    })
}

pub async fn run_enroll_cli(raw_args: &[String]) -> i32 {
    if raw_args.iter().any(|a| a == "-h" || a == "--help") {
        print_enroll_help();
        return 0;
    }
    let args = match parse_enroll_args(raw_args) {
        Ok(parsed) => parsed,
        Err(msg) => {
            eprintln!("fdai-agent enroll: {msg}");
            eprintln!("Run 'fdai-agent enroll --help' for usage.");
            return 2;
        }
    };
    let env = match build_signed_enrollment(&args) {
        Ok(built) => built,
        Err(msg) => {
            eprintln!("fdai-agent enroll: {msg}");
            return 1;
        }
    };
    let body_json = json!({
        "signed_payload": env.signed_payload_b64,
        "proof": env.proof_b64,
    });
    if args.dry_run {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "dry_run": true,
                "target_url": env.target_url,
                "installation_id": env.installation_id,
                "installation_key_id": env.installation_key_id,
                "public_key_b64": env.public_key_b64,
                "channel": args.channel,
                "region": args.region,
                "request_body": body_json,
            }))
            .unwrap_or_default()
        );
        return 0;
    }

    let body_bytes = match serde_json::to_vec(&body_json) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("fdai-agent enroll: failed to encode request: {e}");
            return 1;
        }
    };
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let mut builder = HyperRequest::builder()
        .method("POST")
        .uri(&env.target_url)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("user-agent", "fdai-agent/0.1");
    let mut resolved_bearer = std::env::var("FDAI_HUB_BEARER_TOKEN")
        .or_else(|_| std::env::var("FDAI_AGENT_HUB_BEARER_TOKEN"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if resolved_bearer.is_none() {
        if let Some(ref res) = args.hub_api_resource {
            match default_hub_token_provider().acquire_token(res).await {
                Ok(tok) => resolved_bearer = tok,
                Err(e) => {
                    eprintln!("fdai-agent enroll: failed to acquire hub bearer token: {e}");
                    return 1;
                }
            }
        }
    }
    if let Some(tok) = resolved_bearer {
        if !tok.bytes().any(|b| b < 32 || b == 127) {
            builder = builder.header("authorization", format!("Bearer {tok}"));
        }
    }
    let req = match builder.body(Full::new(Bytes::from(body_bytes))) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("fdai-agent enroll: invalid HTTP request: {e}");
            return 1;
        }
    };
    let resp = match tokio::time::timeout(Duration::from_secs(15), client.request(req)).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            eprintln!("fdai-agent enroll: failed to reach {}: {e}", env.target_url);
            return 1;
        }
        Err(_) => {
            eprintln!("fdai-agent enroll: request timed out ({})", env.target_url);
            return 1;
        }
    };
    let status = resp.status().as_u16();
    let limited = Limited::new(resp.into_body(), MAX_RESPONSE_BYTES);
    let resp_text = match tokio::time::timeout(Duration::from_secs(10), limited.collect()).await {
        Ok(Ok(c)) => String::from_utf8_lossy(&c.to_bytes()).to_string(),
        _ => String::new(),
    };
    if (200..300).contains(&status) {
        println!(
            "Enrollment request submitted (HTTP {status}).\n\
             Installation ID     : {}\n\
             Installation Key ID : {}  (compare out of band in Lifecycle Hub -> Deploy & Connect -> Cluster Approvals)\n\
             Channel / Region    : {} / {}\n\
             Hub Response        : {}",
            env.installation_id, env.installation_key_id, args.channel, args.region, resp_text
        );
        0
    } else {
        eprintln!(
            "fdai-agent enroll: Lifecycle Hub rejected request (HTTP {status}): {resp_text}"
        );
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::ring::signature::{UnparsedPublicKey, ED25519};

    #[test]
    fn parse_and_sign_enrollment_produces_verifiable_ed25519_proof() {
        let raw = vec![
            String::from("--hub-url"),
            String::from("http://127.0.0.1:8021/"),
            String::from("--installation-id"),
            String::from("inst-prod-kr-01"),
            String::from("--channel"),
            String::from("RELEASE_CANDIDATE"),
            String::from("--region"),
            String::from("koreacentral"),
            String::from("--dry-run"),
        ];
        let parsed = parse_enroll_args(&raw).expect("valid args");
        assert_eq!(parsed.hub_url, "http://127.0.0.1:8021");
        assert!(parsed.dry_run);

        let envelope = build_signed_enrollment(&parsed).expect("signed envelope");
        assert_eq!(envelope.installation_key_id.len(), 16);
        assert_eq!(
            envelope.target_url,
            "http://127.0.0.1:8021/v1/installations/inst-prod-kr-01/enrollment-request"
        );

        let payload_bytes = B64.decode(&envelope.signed_payload_b64).expect("payload b64");
        let pub_bytes = B64.decode(&envelope.public_key_b64).expect("pub b64");
        let sig_bytes = B64.decode(&envelope.proof_b64).expect("sig b64");
        UnparsedPublicKey::new(&ED25519, &pub_bytes)
            .verify(&payload_bytes, &sig_bytes)
            .expect("ed25519 signature must verify");
    }

    #[test]
    fn rejects_non_https_remote_hub_url() {
        let raw = vec![
            String::from("--hub-url"),
            String::from("http://hub.example.com"),
            String::from("--installation-id"),
            String::from("inst-prod-01"),
        ];
        assert!(parse_enroll_args(&raw).is_err());
    }
}
