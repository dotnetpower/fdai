use fdai_http_runtime::base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine as _,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::signature::{UnparsedPublicKey, ED25519};
use fdai_http_runtime::serde_json;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const ISSUER_PEM: &str = include_str!("../../../security/integrity/upstream-signing-key.pub");
const SCHEMA: &str = "fdai.installation-entitlement.v1";
const DISTRIBUTION: &str = "fdai-upstream";

struct LicenseNoticeRuntime {
    database: PgConnectionConfig,
    installation: String,
    deployment: String,
    use_accepted_store: bool,
    mounted_grant: Option<String>,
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
    canonical_time(approved_at)
        .ok_or("Use the approved installation's original UTC activation time.")?;
    let runtime = required_runtime()?;
    let installation = pg_quote_literal(&runtime.installation);
    let deployment = pg_quote_literal(&runtime.deployment);
    let anchor = pg_quote_literal(approved_at);
    let operation = async {
        let mut connection = PgWireClient::connect(&runtime.database)
            .await
            .map_err(|_| "Licensing storage is unavailable.")?;
        connection.simple_query(&format!(
            "INSERT INTO licensing_trial (singleton, installation_binding, deployment_binding,
                 activated_at, last_observed_at, revision, clock_blocked)
             SELECT TRUE, {installation}, {deployment}, {anchor}::timestamptz, statement_timestamp(), 1, FALSE
             WHERE {anchor}::timestamptz <= statement_timestamp() ON CONFLICT (singleton) DO NOTHING"
        )).await.map_err(|_| "Trial activation outcome is unconfirmed.")?;
        let check = connection.simple_query(&format!(
            "SELECT 'present' FROM licensing_trial WHERE singleton AND installation_binding = {installation}
             AND deployment_binding = {deployment} AND activated_at = {anchor}::timestamptz"
        )).await.map_err(|_| "Trial activation could not be verified.")?;
        if check.rows.is_empty() {
            return Err("The approved Trial activation time conflicts with an existing binding or is in the future.");
        }
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(8), operation)
        .await
        .map_err(|_| "Trial activation timed out; inspect the original record before retrying.")?
}

impl LicenseNoticeRuntime {
    fn from_env() -> Result<Option<Self>, &'static str> {
        let installation = std::env::var("FDAI_INSTALLATION_BINDING").ok();
        let deployment = std::env::var("FDAI_LICENSE_DEPLOYMENT_BINDING").ok();
        let (installation, deployment) = match (installation, deployment) {
            (None, None) => return Ok(None),
            (Some(i), Some(d)) if is_hex_binding(&i) && is_hex_binding(&d) => (i, d),
            _ => return Err("Both license bindings must be lowercase SHA-256 digests."),
        };
        let dsn = std::env::var("FDAI_STATE_STORE_DSN")
            .or_else(|_| std::env::var("FDAI_DATABASE_URL"))
            .map_err(|_| "The installation licensing state store is unavailable.")?;
        let database = PgConnectionConfig::from_dsn(&dsn)
            .map_err(|_| "The installation licensing database configuration is invalid.")?;
        let use_accepted_store =
            match std::env::var("FDAI_ACCEPTED_INSTALLATION_ENTITLEMENT_SOURCE").as_deref() {
                Ok("postgres") => true,
                Ok("") | Err(std::env::VarError::NotPresent) => false,
                _ => return Err("The accepted entitlement source must be postgres or omitted."),
            };
        let mounted_grant = match std::env::var("FDAI_LICENSE_TOKEN") {
            Ok(token) if token.is_empty() => None,
            Ok(token) => Some(token),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => return Err("The configured installation grant has invalid encoding."),
        };
        if use_accepted_store && mounted_grant.is_some() {
            return Err("The native notice source cannot combine environment license input with persisted licensing state.");
        }
        Ok(Some(Self {
            database,
            installation,
            deployment,
            use_accepted_store,
            mounted_grant,
        }))
    }

    async fn publish_once(&self, key: Option<&[u8]>) -> Result<(), &'static str> {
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
        if let Some(grant) = &self.mounted_grant {
            observation.grant = Some(grant.clone());
        }
        canonical_time(&observation.now_utc).ok_or("Invalid licensing observation time.")?;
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
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            match tokio::time::timeout(Duration::from_secs(8), state.publish_once(key.as_deref()))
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
    use fdai_http_runtime::ring::signature::{Ed25519KeyPair, KeyPair as _};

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
        observed.grant = Some(token.clone());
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
}
