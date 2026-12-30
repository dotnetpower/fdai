// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_http_runtime::base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine as _,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::signature::{
    Ed25519KeyPair, KeyPair as _, UnparsedPublicKey, ED25519,
};
use fdai_http_runtime::serde_json;
use serde::{Deserialize, Serialize};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

mod carrier_delivery;

const ISSUER_PEM: &str = include_str!("../../../security/integrity/upstream-signing-key.pub");
const SCHEMA: &str = "fdai.installation-entitlement.v1";
const DISTRIBUTION: &str = "fdai-upstream";
const MAX_ISSUER_KEY_BYTES: u64 = 4096;

struct LicenseNoticeRuntime {
    database: PgConnectionConfig,
    installation: String,
    deployment: String,
    use_accepted_store: bool,
    mounted_grant: Option<String>,
    delivery: Option<carrier_delivery::CarrierDelivery>,
    staged_carrier: Option<String>,
    commissioning: Option<TrialCommissioningReceipt>,
    trial_eligible: bool,
    issuer_workstation_root: Option<PathBuf>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FullGrant {
    deployment_binding: String,
    distribution_id: String,
    entitlement_id: String,
    installation_binding: String,
    issued_at: String,
    schema_version: String,
}

#[derive(Deserialize)]
struct Observation {
    trial: String,
    now_utc: String,
    grant: Option<String>,
    trial_expires_at: Option<String>,
}

struct PreparedCarrier {
    body: String,
    retained: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrialCommissioningReceipt {
    schema_version: String,
    installation_binding: String,
    deployment_binding: String,
    original_activated_at: String,
}

fn commissioning_receipt() -> Result<Option<TrialCommissioningReceipt>, &'static str> {
    let Some(data) = carrier_delivery::deployment_input(
        "FDAI_TRIAL_COMMISSIONING_RECEIPT_FILE",
        "FDAI_TRIAL_COMMISSIONING_RECEIPT_JSON",
        2048,
        true,
    )?
    else {
        return Ok(None);
    };
    let receipt: TrialCommissioningReceipt =
        serde_json::from_str(&data).map_err(|_| "Invalid approved Trial commissioning receipt.")?;
    if receipt.schema_version != "fdai.trial-commissioning.v1"
        || !is_hex_binding(&receipt.installation_binding)
        || !is_hex_binding(&receipt.deployment_binding)
        || canonical_time(&receipt.original_activated_at).is_none()
    {
        return Err("The approved Trial commissioning receipt doesn't match this installation.");
    }
    Ok(Some(receipt))
}

fn is_hex_binding(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn issuer_spki(pem: &str) -> Option<Vec<u8>> {
    let mut lines = pem.trim().lines();
    if lines.next()? != "-----BEGIN PUBLIC KEY-----"
        || lines.next_back()? != "-----END PUBLIC KEY-----"
    {
        return None;
    }
    let der = STANDARD.decode(lines.collect::<String>()).ok()?;
    let prefix = [
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    let key: [u8; 32] = der.strip_prefix(&prefix)?.try_into().ok()?;
    Some(key.to_vec())
}

fn is_local_execution_venue() -> bool {
    std::env::var("FDAI_EXECUTION_VENUE")
        .ok()
        .is_some_and(|venue| venue.trim().eq_ignore_ascii_case("local"))
}

fn resolve_checkout_root() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("FDAI_REPO_ROOT") {
        let root = PathBuf::from(explicit);
        if root.is_dir() {
            return Some(root);
        }
    }
    let cwd = std::env::current_dir().ok()?;
    for ancestor in cwd.ancestors() {
        if ancestor.join(".git").exists() {
            return Some(ancestor.to_path_buf());
        }
    }
    Some(cwd)
}

#[cfg(target_os = "linux")]
fn open_no_follow_nonblock_flags() -> i32 {
    #[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
    {
        0x10000 | 0x800
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
    {
        0x20000 | 0x800
    }
}

#[cfg(unix)]
fn current_effective_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata("/proc/self").ok().map(|meta| meta.uid())
}

fn verify_issuer_workstation(root: &Path, expected_public_key: &[u8]) -> bool {
    if expected_public_key.len() != 32 {
        return false;
    }
    if std::fs::symlink_metadata(root.join(".git")).is_err() {
        return false;
    }
    let secrets_dir = root.join("secrets");
    let Ok(secrets_meta) = std::fs::symlink_metadata(&secrets_dir) else {
        return false;
    };
    if secrets_meta.file_type().is_symlink() || !secrets_meta.is_dir() {
        return false;
    }
    let key_path = secrets_dir.join("integrity-signing-key.pem");
    let Ok(pre_meta) = std::fs::symlink_metadata(&key_path) else {
        return false;
    };
    if pre_meta.file_type().is_symlink() || !pre_meta.is_file() {
        return false;
    }

    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(open_no_follow_nonblock_flags());
    }
    let Ok(file) = options.open(&key_path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() > MAX_ISSUER_KEY_BYTES {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if meta.dev() != pre_meta.dev() || meta.ino() != pre_meta.ino() {
            return false;
        }
        if meta.mode() & 0o7777 != 0o600 {
            return false;
        }
        let Some(euid) = current_effective_uid() else {
            return false;
        };
        if meta.uid() != euid {
            return false;
        }
    }

    let mut raw = Vec::new();
    if file
        .take(MAX_ISSUER_KEY_BYTES + 1)
        .read_to_end(&mut raw)
        .is_err()
        || raw.len() as u64 > MAX_ISSUER_KEY_BYTES
    {
        return false;
    }
    let Ok(pem) = std::str::from_utf8(&raw) else {
        return false;
    };
    let mut lines = pem.trim().lines().map(str::trim);
    if lines.next() != Some("-----BEGIN PRIVATE KEY-----")
        || lines.next_back() != Some("-----END PRIVATE KEY-----")
    {
        return false;
    }
    let Ok(der) = STANDARD.decode(lines.collect::<String>()) else {
        return false;
    };
    let Ok(key_pair) = Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der) else {
        return false;
    };
    key_pair.public_key().as_ref() == expected_public_key
}

fn canonical_time(raw: &str) -> Option<String> {
    let body = raw.strip_suffix('Z')?;
    if body.len() != 19 && body.len() != 26 {
        return None;
    }
    if !body.bytes().enumerate().all(|(index, b)| match index {
        4 | 7 => b == b'-',
        10 => b == b'T',
        13 | 16 => b == b':',
        19 => b == b'.',
        _ => b.is_ascii_digit(),
    }) {
        return None;
    }
    let year = body[..4].parse::<u16>().ok()?;
    let month = body[5..7].parse::<usize>().ok()?;
    let day = body[8..10].parse::<u8>().ok()?;
    let max_day = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return None,
    };
    if year == 0
        || !(1..=max_day).contains(&day)
        || body[11..13].parse::<u8>().ok()? > 23
        || body[14..16].parse::<u8>().ok()? > 59
        || body[17..19].parse::<u8>().ok()? > 59
    {
        return None;
    }
    Some(if body.len() == 19 {
        format!("{body}.000000")
    } else {
        body.to_owned()
    })
}

fn verifies_full_grant(
    token: &str,
    installation: &str,
    deployment: &str,
    now: &str,
    public_key: &[u8],
) -> bool {
    let validated = || -> Option<()> {
        if token.len() > 8192 || !is_hex_binding(installation) || !is_hex_binding(deployment) {
            return None;
        }
        let (encoded, signature) = token.split_once('.')?;
        let (document, sig) = (
            URL_SAFE_NO_PAD.decode(encoded).ok()?,
            URL_SAFE_NO_PAD.decode(signature).ok()?,
        );
        if URL_SAFE_NO_PAD.encode(&document) != encoded || URL_SAFE_NO_PAD.encode(&sig) != signature
        {
            return None;
        }
        UnparsedPublicKey::new(&ED25519, public_key)
            .verify(&document, &sig)
            .ok()?;
        let claims: FullGrant = serde_json::from_slice(&document).ok()?;
        let id = claims.entitlement_id.as_bytes();
        if claims.schema_version != SCHEMA
            || claims.distribution_id != DISTRIBUTION
            || claims.installation_binding != installation
            || claims.deployment_binding != deployment
            || !(3..=128).contains(&id.len())
            || !(id[0].is_ascii_lowercase() || id[0].is_ascii_digit())
            || !id.iter().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            })
            || claims.issued_at.ends_with(".000000Z")
            || canonical_time(&claims.issued_at)? > canonical_time(now)?
            || serde_json::to_vec(&claims).ok()? != document
        {
            return None;
        }
        Some(())
    };
    validated().is_some()
}

fn notice(
    observation: &Observation,
    installation: &str,
    deployment: &str,
    key: Option<&[u8]>,
) -> &'static str {
    if let Some(grant) = &observation.grant {
        return if key.is_some_and(|key| {
            verifies_full_grant(grant, installation, deployment, &observation.now_utc, key)
        }) {
            "none"
        } else {
            "not-activated"
        };
    }
    match observation.trial.as_str() {
        "active" => "none",
        "expired" => "evaluation-ended",
        _ => "not-activated",
    }
}

fn required_runtime() -> Result<LicenseNoticeRuntime, &'static str> {
    LicenseNoticeRuntime::from_env()?.ok_or("Both installation licensing bindings are required.")
}

pub async fn publish_once_from_env() -> Result<(), &'static str> {
    let runtime = required_runtime()?;
    let key = issuer_spki(ISSUER_PEM);
    tokio::time::timeout(Duration::from_secs(8), runtime.publish_once(key.as_deref()))
        .await
        .map_err(|_| "Licensing notice publication timed out.")?
}

pub async fn activate_trial_from_env(approved_at: &str) -> Result<(), &'static str> {
    let anchor = canonical_time(approved_at)
        .ok_or("Use the approved installation's original UTC activation time.")?;
    let runtime = required_runtime()?;
    if runtime.commissioning.as_ref().is_some_and(|receipt| {
        canonical_time(&receipt.original_activated_at).as_ref() != Some(&anchor)
    }) {
        return Err(
            "The requested Trial anchor doesn't match the mounted approved commissioning receipt.",
        );
    }
    require_commissioned(commission_trial(&runtime, approved_at).await?)
}

pub async fn commission_approved_trial_from_env() -> Result<(), &'static str> {
    let runtime = required_runtime()?;
    let receipt = runtime
        .commissioning
        .as_ref()
        .ok_or("An approved Trial commissioning receipt is required.")?;
    require_commissioned(commission_trial(&runtime, &receipt.original_activated_at).await?)
}

fn require_commissioned(verified: bool) -> Result<(), &'static str> {
    verified.then_some(()).ok_or(
        "The approved Trial anchor conflicts with the original retained commissioning state.",
    )
}

async fn commission_trial(
    runtime: &LicenseNoticeRuntime,
    approved_at: &str,
) -> Result<bool, &'static str> {
    if !runtime.trial_eligible {
        return Ok(false);
    }
    let installation = pg_quote_literal(&runtime.installation);
    let deployment = pg_quote_literal(&runtime.deployment);
    let anchor = pg_quote_literal(approved_at);
    let operation = async {
        let mut connection = PgWireClient::connect(&runtime.database)
            .await
            .map_err(|_| "Licensing storage is unavailable.")?;
        connection.simple_query(&format!(
            "WITH commissioned AS (
                INSERT INTO licensing_trial_commissioning_receipt
                    (singleton, installation_binding, deployment_binding, original_activated_at, consumed_at)
                SELECT TRUE, {installation}, {deployment}, {anchor}::timestamptz, statement_timestamp()
                WHERE {anchor}::timestamptz <= statement_timestamp()
                    AND NOT EXISTS (SELECT 1 FROM licensing_trial WHERE singleton AND
                        (installation_binding <> {installation} OR deployment_binding <> {deployment}
                        OR activated_at <> {anchor}::timestamptz))
                ON CONFLICT (singleton) DO NOTHING RETURNING *
             )
             INSERT INTO licensing_trial (singleton, installation_binding, deployment_binding,
                 activated_at, last_observed_at, revision, clock_blocked)
             SELECT TRUE, installation_binding, deployment_binding, original_activated_at, consumed_at, 1, FALSE
             FROM commissioned ON CONFLICT (singleton) DO NOTHING"
        )).await.map_err(|_| "Trial activation outcome is unconfirmed.")?;
        let check = connection.simple_query(&format!(
            "SELECT 'present' FROM licensing_trial WHERE singleton AND installation_binding = {installation}
             AND deployment_binding = {deployment} AND activated_at = {anchor}::timestamptz"
        )).await.map_err(|_| "Trial activation could not be verified.")?;
        Ok(!check.rows.is_empty())
    };
    tokio::time::timeout(Duration::from_secs(8), operation)
        .await
        .map_err(|_| "Trial activation timed out; inspect the original record before retrying.")?
}

impl LicenseNoticeRuntime {
    fn from_env() -> Result<Option<Self>, &'static str> {
        let local_venue = is_local_execution_venue();
        let checkout_root = if local_venue {
            resolve_checkout_root()
        } else {
            None
        };
        let issuer_key = issuer_spki(ISSUER_PEM);
        let issuer_workstation_verified = checkout_root.as_deref().is_some_and(|root| {
            issuer_key
                .as_deref()
                .is_some_and(|key| verify_issuer_workstation(root, key))
        });

        let installation = std::env::var("FDAI_INSTALLATION_BINDING").ok();
        let deployment = std::env::var("FDAI_LICENSE_DEPLOYMENT_BINDING").ok();
        let commissioning = commissioning_receipt()?;
        let (installation, deployment) = match (installation, deployment, commissioning.as_ref()) {
            (None, None, None) if issuer_workstation_verified => (String::new(), String::new()),
            (None, None, None) => return Ok(None),
            (None, None, Some(receipt)) => (
                receipt.installation_binding.clone(),
                receipt.deployment_binding.clone(),
            ),
            (Some(i), Some(d), receipt)
                if is_hex_binding(&i)
                    && is_hex_binding(&d)
                    && receipt.is_none_or(|receipt| {
                        receipt.installation_binding == i && receipt.deployment_binding == d
                    }) =>
            {
                (i, d)
            }
            _ => return Err("Both license bindings must be lowercase SHA-256 digests."),
        };
        let dsn = std::env::var("FDAI_STATE_STORE_DSN")
            .or_else(|_| std::env::var("FDAI_DATABASE_URL"))
            .map_err(|_| "The installation licensing state store is unavailable.")?;
        let database = PgConnectionConfig::from_dsn(&dsn)
            .map_err(|_| "The installation licensing database configuration is invalid.")?;
        let (use_accepted_store, delivery) =
            match std::env::var("FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE").as_deref() {
                Ok("postgres") => (true, None),
                Ok("carrier") => (false, Some(carrier_delivery::CarrierDelivery::from_env()?)),
                Ok("") | Err(std::env::VarError::NotPresent) => (false, None),
                _ => {
                    return Err(
                        "The accepted entitlement source must be postgres, carrier or omitted.",
                    )
                }
            };
        let mounted_grant = match std::env::var("FDAI_LICENSE_TOKEN") {
            Ok(token) if token.is_empty() => None,
            Ok(token) => Some(token),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => return Err("The configured installation grant has invalid encoding."),
        };
        if (use_accepted_store || delivery.is_some()) && mounted_grant.is_some() {
            return Err("The native notice source cannot combine environment license input with persisted licensing state.");
        }
        let staged_carrier = if delivery.is_some() {
            carrier_delivery::staged_carrier_input()?
        } else {
            None
        };
        let trial_eligible = match std::env::var("FDAI_INSTALLATION_TRIAL_ELIGIBLE").as_deref() {
            Ok("1") | Err(std::env::VarError::NotPresent) => true,
            Ok("0") => false,
            _ => return Err("The approved edition Trial flag must be 0 or 1."),
        };
        Ok(Some(Self {
            database,
            installation,
            deployment,
            use_accepted_store,
            mounted_grant,
            delivery,
            staged_carrier,
            commissioning,
            trial_eligible,
            issuer_workstation_root: checkout_root,
        }))
    }

    async fn read_carrier(
        &self,
        issuer_key: Option<&[u8]>,
    ) -> Result<Option<PreparedCarrier>, &'static str> {
        let Some(delivery) = &self.delivery else {
            return Ok(None);
        };
        let installation = pg_quote_literal(&self.installation);
        let deployment = pg_quote_literal(&self.deployment);
        let receipt = PgWireClient::query_once(
            &self.database,
            &format!(
            "SELECT CASE WHEN encode(sha256(convert_to(carrier, 'UTF8')), 'hex') = carrier_digest
                 THEN carrier ELSE '' END FROM licensing_accepted_carrier
             WHERE installation_binding = {installation} AND deployment_binding = {deployment}"
        ),
        )
        .await
        .map_err(|_| "Could not read the original licensing carrier receipt.")?;
        if let Some(carrier) = receipt
            .rows
            .into_iter()
            .next()
            .and_then(|row| row.into_iter().next())
            .flatten()
        {
            return Ok(Some(PreparedCarrier {
                body: carrier,
                retained: true,
            }));
        }
        if let Some(ref staged) = self.staged_carrier {
            let staged_check = async {
                let token = delivery.open(staged, &self.installation, &self.deployment)?;
                let clock = PgWireClient::query_once(
                    &self.database,
                    "SELECT to_char(statement_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')",
                )
                .await
                .map_err(|_| "Could not read the verified delivery clock.")?;
                let now = clock
                    .rows
                    .first()
                    .and_then(|row| row.first())
                    .and_then(Option::as_deref)
                    .ok_or("Could not read the verified delivery clock.")?;
                if !issuer_key.is_some_and(|key| {
                    verifies_full_grant(&token, &self.installation, &self.deployment, now, key)
                }) {
                    return Err(
                        "The Hub-staged carrier didn't contain an exact issuer-verified grant.",
                    );
                }
                Ok::<_, &'static str>(PreparedCarrier {
                    body: staged.clone(),
                    retained: false,
                })
            }
            .await;
            match staged_check {
                Ok(prepared) => return Ok(Some(prepared)),
                Err(message) => {
                    eprintln!("licensing staged carrier rejected: {message}");
                }
            }
        }
        match tokio::time::timeout(
            Duration::from_secs(8),
            async {
                let Some(carrier) = delivery.receive(&self.installation, &self.deployment).await? else {
                    return Ok(None);
                };
                let token = delivery.open(&carrier, &self.installation, &self.deployment)?;
                let clock = PgWireClient::query_once(&self.database,
                    "SELECT to_char(statement_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')",
                ).await.map_err(|_| "Could not read the verified delivery clock.")?;
                let now = clock.rows.first().and_then(|row| row.first()).and_then(Option::as_deref)
                    .ok_or("Could not read the verified delivery clock.")?;
                if !issuer_key.is_some_and(|key| verifies_full_grant(&token, &self.installation, &self.deployment, now, key)) {
                    return Err("The staged carrier didn't contain an exact issuer-verified grant.");
                }
                delivery.reserve(&carrier).await?;
                Ok(Some(PreparedCarrier { body: carrier, retained: false }))
            },
        )
        .await
        {
            Ok(Ok(carrier)) => Ok(carrier),
            Ok(Err(message)) => {
                eprintln!("licensing carrier delivery deferred: {message}");
                Ok(None)
            }
            Err(_) => {
                eprintln!("licensing carrier delivery timed out");
                Ok(None)
            }
        }
    }

    async fn verify_and_accept_carrier(
        &self,
        connection: &mut PgWireClient,
        carrier: &str,
        now: &str,
        key: Option<&[u8]>,
    ) -> Result<String, &'static str> {
        let delivery = self
            .delivery
            .as_ref()
            .ok_or("The licensing carrier source is disabled.")?;
        let token = delivery.open(carrier, &self.installation, &self.deployment)?;
        if !key.is_some_and(|key| {
            verifies_full_grant(&token, &self.installation, &self.deployment, now, key)
        }) {
            return Err("The opaque delivery didn't contain an exact issuer-verified grant.");
        }
        if !carrier
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'\\')
        {
            return Err("The accepted carrier encoding is not the canonical compact ASCII format.");
        }
        let installation = pg_quote_literal(&self.installation);
        let deployment = pg_quote_literal(&self.deployment);
        let carrier = pg_quote_literal(carrier);
        let digest = format!("encode(sha256(convert_to({carrier}, 'UTF8')), 'hex')");
        connection.simple_query(&format!(
            "INSERT INTO licensing_accepted_carrier (installation_binding, deployment_binding, carrier, carrier_digest, accepted_at)
             VALUES ({installation}, {deployment}, {carrier}, {digest}, statement_timestamp()) ON CONFLICT DO NOTHING"
        )).await.map_err(|_| "Could not retain the verified opaque carrier receipt.")?;
        let receipt = connection.simple_query(&format!(
            "SELECT 'verified' FROM licensing_accepted_carrier WHERE installation_binding = {installation}
             AND deployment_binding = {deployment} AND carrier_digest = {digest} AND carrier = {carrier}"
        )).await.map_err(|_| "Could not verify the retained opaque carrier receipt.")?;
        if receipt.rows.is_empty() {
            return Err(
                "The delivered entitlement conflicts with the original retained carrier receipt.",
            );
        }
        Ok(token)
    }

    async fn publish_direct_notice(&self, resolved: &str) -> Result<(), &'static str> {
        let mut connection = PgWireClient::connect(&self.database)
            .await
            .map_err(|_| "Licensing storage is unavailable.")?;
        connection
            .simple_query(
                "BEGIN; SELECT pg_advisory_xact_lock(hashtext('fdai.licensing.notice.v1'))",
            )
            .await
            .map_err(|_| "Could not serialize licensing notice publication.")?;
        let resolved = pg_quote_literal(resolved);
        connection
            .simple_query(&format!(
                "INSERT INTO licensing_entitlement_state (singleton, notice, observed_at, trial_expires_at)
             VALUES (TRUE, {resolved}, statement_timestamp(), NULL)
             ON CONFLICT (singleton) DO UPDATE SET notice = EXCLUDED.notice,
                observed_at = EXCLUDED.observed_at, trial_expires_at = EXCLUDED.trial_expires_at;
             COMMIT"
            ))
            .await
            .map_err(|_| "Could not publish the resolved licensing notice.")?;
        Ok(())
    }

    async fn publish_once(&self, key: Option<&[u8]>) -> Result<(), &'static str> {
        if let Some(root) = &self.issuer_workstation_root {
            if key.is_some_and(|expected| verify_issuer_workstation(root, expected)) {
                return self.publish_direct_notice("none").await;
            }
            if self.installation.is_empty() {
                return self.publish_direct_notice("not-activated").await;
            }
        }
        let carrier = self.read_carrier(key).await?;
        let installation = pg_quote_literal(&self.installation);
        let deployment = pg_quote_literal(&self.deployment);
        let grant = if self.use_accepted_store {
            format!("(SELECT CASE WHEN a.acceptance_id IS NOT NULL
                    AND encode(sha256(convert_to(e.token_value, 'UTF8')), 'hex') = e.token_digest
                    THEN e.token_value ELSE '' END
                FROM licensing_accepted_entitlement e
                LEFT JOIN licensing_entitlement_acceptance_audit a
                    USING (installation_binding, deployment_binding, acceptance_id, token_digest)
                WHERE e.installation_binding = {installation} AND e.deployment_binding = {deployment})")
        } else {
            String::from("NULL::text")
        };
        let sql = format!(
            "WITH visited AS (
                UPDATE licensing_trial SET clock_blocked = clock_blocked OR statement_timestamp() < last_observed_at,
                    last_observed_at = GREATEST(last_observed_at, statement_timestamp()), revision = revision + 1
                WHERE singleton AND installation_binding = {installation} AND deployment_binding = {deployment}
                RETURNING activated_at + interval '720 hours' AS deadline,
                  CASE WHEN clock_blocked THEN 'blocked'
                    WHEN statement_timestamp() >= activated_at + interval '720 hours' THEN 'expired'
                    ELSE 'active' END AS state
            ) SELECT json_build_object('trial', COALESCE((SELECT state FROM visited), 'missing'),
                'now_utc', to_char(statement_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'),
                'trial_expires_at', (SELECT to_char(deadline AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') FROM visited),
                'grant', {grant})::text"
        );
        let mut connection = PgWireClient::connect(&self.database)
            .await
            .map_err(|_| "Licensing storage is unavailable.")?;
        // Take the lock in an earlier statement so a waiting publisher samples the clock after it acquires the lock.
        connection
            .simple_query(
                "BEGIN; SELECT pg_advisory_xact_lock(hashtext('fdai.licensing.notice.v1'))",
            )
            .await
            .map_err(|_| "Could not serialize licensing notice publication.")?;
        let result = connection
            .simple_query(&sql)
            .await
            .map_err(|_| "Could not read the bound licensing state.")?;
        let row = result
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .ok_or("Missing bound licensing observation.")?;
        let mut observation: Observation =
            serde_json::from_str(row).map_err(|_| "Invalid bound licensing observation.")?;
        if !self.trial_eligible {
            observation.trial = "missing".into();
            observation.trial_expires_at = None;
        }
        if let Some(grant) = &self.mounted_grant {
            observation.grant = Some(grant.clone());
        }
        canonical_time(&observation.now_utc).ok_or("Invalid licensing observation time.")?;
        if let Some(carrier) = carrier {
            match self
                .verify_and_accept_carrier(
                    &mut connection,
                    &carrier.body,
                    &observation.now_utc,
                    key,
                )
                .await
            {
                Ok(token) => observation.grant = Some(token),
                Err(message) if carrier.retained => {
                    eprintln!("licensing carrier receipt rejected: {message}");
                    observation.grant = Some(String::new());
                }
                Err(message) => return Err(message),
            }
        }
        let resolved = notice(&observation, &self.installation, &self.deployment, key);
        let trial_expires_at = if resolved == "none" && observation.grant.is_none() {
            let deadline = observation
                .trial_expires_at
                .as_deref()
                .ok_or("Missing active Trial deadline.")?;
            canonical_time(deadline).ok_or("Invalid active Trial deadline.")?;
            format!("{}::timestamptz", pg_quote_literal(deadline))
        } else {
            "NULL".to_owned()
        };
        let resolved = pg_quote_literal(resolved);
        let observed_at = pg_quote_literal(&observation.now_utc);
        connection
            .simple_query(&format!(
                "INSERT INTO licensing_entitlement_state (singleton, notice, observed_at, trial_expires_at)
             VALUES (TRUE, {resolved}, {observed_at}::timestamptz, {trial_expires_at})
             ON CONFLICT (singleton) DO UPDATE SET notice = EXCLUDED.notice,
                observed_at = EXCLUDED.observed_at, trial_expires_at = EXCLUDED.trial_expires_at;
             COMMIT"
            ))
            .await
            .map_err(|_| "Could not publish the resolved licensing notice.")?;
        Ok(())
    }
}

pub fn spawn_from_env() {
    let state = match LicenseNoticeRuntime::from_env() {
        Ok(Some(state)) => state,
        Ok(None) => return,
        Err(error) => {
            eprintln!("licensing notice setup failed: {error}");
            return;
        }
    };
    let key = issuer_spki(ISSUER_PEM);
    if key.is_none() {
        eprintln!("licensing notice: packaged issuer public key unavailable");
    }
    tokio::spawn(async move {
        let mut pending = state.commissioning.as_ref();
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if let Some(receipt) = pending {
                match commission_trial(&state, &receipt.original_activated_at).await {
                    Ok(true) => pending = None,
                    Ok(false) => {
                        eprintln!("licensing notice: approved Trial anchor conflicts with the retained state");
                        pending = None;
                    }
                    Err(message) => {
                        eprintln!("licensing notice: approved commissioning deferred: {message}")
                    }
                }
            }
            match tokio::time::timeout(Duration::from_secs(16), state.publish_once(key.as_deref()))
                .await
            {
                Ok(Ok(())) => {}
                Ok(Err(error)) => eprintln!("licensing notice publication failed: {error}"),
                Err(_) => eprintln!("licensing notice publication timed out"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_full_grant_changes_notice_only_for_the_exact_installation() -> Result<(), String> {
        let key = Ed25519KeyPair::from_seed_unchecked(&[11; 32]).map_err(|e| e.to_string())?;
        let installation = "a".repeat(64);
        let deployment = "b".repeat(64);
        let now = "2026-12-20T01:00:00.000000Z";
        assert!(issuer_spki(ISSUER_PEM).is_some());
        let mut observed = Observation {
            trial: "expired".into(),
            now_utc: now.into(),
            grant: None,
            trial_expires_at: None,
        };
        assert_eq!(
            notice(&observed, &installation, &deployment, None),
            "evaluation-ended"
        );
        let document = serde_json::to_vec(&FullGrant {
            installation_binding: installation.clone(),
            deployment_binding: deployment.clone(),
            schema_version: SCHEMA.into(),
            entitlement_id: "fixture-grant".into(),
            distribution_id: DISTRIBUTION.into(),
            issued_at: "2026-12-20T00:01:00Z".into(),
        })
        .map_err(|e| e.to_string())?;
        let sig = key.sign(&document);
        let token = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(document),
            URL_SAFE_NO_PAD.encode(sig.as_ref())
        );
        use fdai_http_runtime::installation_entitlement_transport as codec;
        let private = [17; 32];
        let recipient_public = codec::entitlement_recipient_public_key(&private);
        let recipient = codec::entitlement_recipient(&recipient_public, &installation, &deployment)
            .map_err(|e| e.to_string())?;
        let carrier =
            codec::seal_entitlement_token(token.as_bytes(), &recipient, &recipient_public)
                .map_err(|e| e.to_string())?;
        let delivered = codec::unseal_entitlement_token(&carrier, &recipient, &private)
            .map_err(|e| e.to_string())?;
        observed.grant = Some(String::from_utf8(delivered).map_err(|e| e.to_string())?);
        assert_eq!(
            notice(
                &observed,
                &installation,
                &deployment,
                Some(key.public_key().as_ref())
            ),
            "none"
        );
        assert_eq!(
            notice(
                &observed,
                &installation,
                &"c".repeat(64),
                Some(key.public_key().as_ref())
            ),
            "not-activated"
        );
        assert_eq!(
            notice(&observed, &installation, &deployment, None),
            "not-activated"
        );
        observed.now_utc = "2026-12-19T23:59:59Z".into();
        assert_eq!(
            notice(
                &observed,
                &installation,
                &deployment,
                Some(key.public_key().as_ref())
            ),
            "not-activated"
        );
        assert!(!verifies_full_grant(
            &format!("{token}="),
            &installation,
            &deployment,
            now,
            key.public_key().as_ref()
        ));
        Ok(())
    }

    #[test]
    fn issuer_workstation_verification_requires_git_0600_regular_matching_key() -> Result<(), String>
    {
        let seed = [23_u8; 32];
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|e| e.to_string())?;
        let expected_pub = pair.public_key().as_ref();
        let mut pkcs8_v1 = vec![
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
            0x04, 0x20,
        ];
        pkcs8_v1.extend_from_slice(&seed);
        let pem = format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            STANDARD.encode(&pkcs8_v1)
        );

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fdai-issuer-ws-test-{}-{nanos}",
            std::process::id()
        ));
        let secrets = root.join("secrets");
        std::fs::create_dir_all(&secrets).map_err(|e| e.to_string())?;
        let key_path = secrets.join("integrity-signing-key.pem");
        std::fs::write(&key_path, &pem).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
        }

        // Missing .git marker -> rejected.
        assert!(!verify_issuer_workstation(&root, expected_pub));

        // Add .git marker -> verified.
        std::fs::create_dir(root.join(".git")).map_err(|e| e.to_string())?;
        assert!(verify_issuer_workstation(&root, expected_pub));

        // Wrong expected public key -> rejected.
        let other = Ed25519KeyPair::from_seed_unchecked(&[99_u8; 32]).map_err(|e| e.to_string())?;
        assert!(!verify_issuer_workstation(
            &root,
            other.public_key().as_ref()
        ));

        // Group/world-readable mode -> rejected.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o644))
                .map_err(|e| e.to_string())?;
            assert!(!verify_issuer_workstation(&root, expected_pub));

            // Symlink -> rejected.
            let target_key = root.join("external-key.pem");
            std::fs::write(&target_key, &pem).map_err(|e| e.to_string())?;
            std::fs::set_permissions(&target_key, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
            std::fs::remove_file(&key_path).map_err(|e| e.to_string())?;
            std::os::unix::fs::symlink(&target_key, &key_path).map_err(|e| e.to_string())?;
            assert!(!verify_issuer_workstation(&root, expected_pub));
        }

        let _ = std::fs::remove_dir_all(&root);
        Ok(())
    }

    #[test]
    fn staged_opaque_carrier_decrypts_and_verifies_only_for_exact_recipient_and_issuer()
    -> Result<(), String> {
        use fdai_http_runtime::installation_entitlement_transport as codec;

        let issuer = Ed25519KeyPair::from_seed_unchecked(&[31_u8; 32]).map_err(|e| e.to_string())?;
        let wrong_issuer =
            Ed25519KeyPair::from_seed_unchecked(&[32_u8; 32]).map_err(|e| e.to_string())?;
        let installation = "d".repeat(64);
        let deployment = "e".repeat(64);
        let now = "2026-12-22T12:00:00.000000Z";
        let document = serde_json::to_vec(&FullGrant {
            installation_binding: installation.clone(),
            deployment_binding: deployment.clone(),
            schema_version: SCHEMA.into(),
            entitlement_id: "staged-enterprise-grant".into(),
            distribution_id: DISTRIBUTION.into(),
            issued_at: "2026-12-22T11:00:00Z".into(),
        })
        .map_err(|e| e.to_string())?;
        let sig = issuer.sign(&document);
        let token = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(document),
            URL_SAFE_NO_PAD.encode(sig.as_ref())
        );

        let recipient_private = [41_u8; 32];
        let recipient_pub = codec::entitlement_recipient_public_key(&recipient_private);
        let recipient = codec::entitlement_recipient(&recipient_pub, &installation, &deployment)
            .map_err(|e| e.to_string())?;
        let sealed = codec::seal_entitlement_token(token.as_bytes(), &recipient, &recipient_pub)
            .map_err(|e| e.to_string())?;
        let carrier_ascii = String::from_utf8(sealed).map_err(|e| e.to_string())?;

        // Matching recipient + matching issuer unlocks "none" (watermark-free Enterprise).
        let delivery = carrier_delivery::CarrierDelivery::from_private_key_for_test(recipient_private);
        let opened = delivery
            .open(&carrier_ascii, &installation, &deployment)
            .map_err(|e| e.to_string())?;
        assert!(verifies_full_grant(
            &opened,
            &installation,
            &deployment,
            now,
            issuer.public_key().as_ref()
        ));
        let obs = Observation {
            trial: "missing".into(),
            now_utc: now.into(),
            grant: Some(opened.clone()),
            trial_expires_at: None,
        };
        assert_eq!(
            notice(&obs, &installation, &deployment, Some(issuer.public_key().as_ref())),
            "none"
        );
        // Wrong issuer public key -> fail-closed not-activated.
        assert_eq!(
            notice(
                &obs,
                &installation,
                &deployment,
                Some(wrong_issuer.public_key().as_ref())
            ),
            "not-activated"
        );
        // Wrong recipient private key -> fails decryption.
        let wrong_delivery = carrier_delivery::CarrierDelivery::from_private_key_for_test([42_u8; 32]);
        assert!(wrong_delivery
            .open(&carrier_ascii, &installation, &deployment)
            .is_err());
        Ok(())
    }
}
