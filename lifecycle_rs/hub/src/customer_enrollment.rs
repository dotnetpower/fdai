// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use crate::hub_bootstrap::{validate_azure_subscription_id, validate_release_hub_url};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::{header::HeaderValue, Request, Uri};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use std::io::{self, IsTerminal as _, Read, Write as _};
use std::path::Path;
use std::time::Duration;

const CLAIM_PATH: &str = "/v1/customer-installations/claim";
const OBSERVATION_PATH: &str = "/v1/customer-installations/observations";
const INPUT_MAX: u64 = 128;
const RESPONSE_MAX: usize = 2_048;
const ORIGIN: &str = "FDAI_CUSTOMER_RELEASE_HUB_ORIGIN";
const CREDENTIAL_FILE: &str = "FDAI_CUSTOMER_INSTALLATION_CREDENTIAL_FILE";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnrollmentReceipt {
    pub installation_id: String,
    pub enrolled: bool,
}

fn https_origin(origin: &str) -> Result<String, &'static str> {
    let url =
        validate_release_hub_url(origin).map_err(|_| "Invalid customer Release Hub origin.")?;
    let uri: Uri = url
        .parse()
        .map_err(|_| "Invalid customer Release Hub origin.")?;
    if uri.scheme_str() != Some("https")
        || uri.authority().is_none()
        || uri.path() != "/"
        || uri.query().is_some()
    {
        return Err("The customer Release Hub origin must be an HTTPS origin without a path.");
    }
    Ok(url)
}

pub(crate) fn approved_origin(expected: Option<&str>) -> Result<String, &'static str> {
    let origin = std::env::var(ORIGIN)
        .map_err(|_| "Configure the independently trusted customer Release Hub HTTPS origin.")?;
    let approved = https_origin(&origin)?;
    if expected.is_some_and(|value| https_origin(value).as_ref() != Ok(&approved)) {
        return Err("The selected Release Hub doesn't match the approved installation origin.");
    }
    Ok(approved)
}

fn valid_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn read_bounded(input: impl Read) -> Result<String, &'static str> {
    let mut buffer = String::new();
    input
        .take(INPUT_MAX + 1)
        .read_to_string(&mut buffer)
        .map_err(|_| "Could not read the private enrollment input.")?;
    if buffer.len() as u64 > INPUT_MAX {
        return Err("Enrollment input exceeded its size limit.");
    }
    Ok(buffer)
}

fn credential(path: &Path) -> Result<String, &'static str> {
    let file = std::fs::File::open(path)
        .map_err(|_| "Could not read the private installation credential file.")?;
    let metadata = file
        .metadata()
        .map_err(|_| "Could not inspect the installation credential file.")?;
    if !metadata.is_file() || metadata.len() > INPUT_MAX {
        return Err("The installation credential must be a bounded regular file.");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("The installation credential file must be readable by its owner only.");
        }
    }
    let raw = read_bounded(file)?;
    let token = raw.trim();
    if !valid_hex(token, 64) {
        return Err("The installation credential file must contain a 256-bit lowercase hex value.");
    }
    Ok(token.to_owned())
}

pub fn normalize_private_serial(serial: &str) -> Result<String, &'static str> {
    let normalized = serial.trim().to_ascii_uppercase();
    if normalized.len() != 19
        || !normalized.bytes().enumerate().all(|(index, b)| {
            if matches!(index, 4 | 9 | 14) {
                b == b'-'
            } else {
                b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(&b)
            }
        })
    {
        return Err("Enter a customer installation serial with four groups of four characters.");
    }
    Ok(normalized)
}

fn target_id(value: &str) -> Result<String, &'static str> {
    let id =
        validate_azure_subscription_id(value).map_err(|_| "Invalid Azure target identifier.")?;
    if id.is_empty() || id == "00000000-0000-0000-0000-000000000000" {
        return Err("An explicit nonzero Azure tenant and subscription are required.");
    }
    Ok(id.to_ascii_lowercase())
}

fn receipt(raw: &[u8]) -> Result<EnrollmentReceipt, &'static str> {
    let result: EnrollmentReceipt = serde_json::from_slice(raw)
        .map_err(|_| "The Release Hub returned an invalid enrollment receipt.")?;
    if !result.enrolled
        || !result
            .installation_id
            .strip_prefix("ins-")
            .is_some_and(|id| valid_hex(id, 32))
    {
        return Err("The Release Hub did not confirm enrollment.");
    }
    Ok(result)
}

pub async fn enroll(
    serial: &str,
    tenant: &str,
    subscription: &str,
    expected_origin: Option<&str>,
) -> Result<EnrollmentReceipt, &'static str> {
    let serial = normalize_private_serial(serial)?;
    let tenant_id = target_id(tenant)?;
    let subscription_id = target_id(subscription)?;
    let payload = serde_json::json!({ "serial": serial, "tenant_id": tenant_id, "subscription_id": subscription_id });
    let bytes = send(CLAIM_PATH, expected_origin, &payload).await?;
    receipt(&bytes)
}

async fn send(
    path: &str,
    expected_origin: Option<&str>,
    payload: &serde_json::Value,
) -> Result<Bytes, &'static str> {
    let approved_origin = approved_origin(expected_origin)?;
    let credential_path = std::env::var_os(CREDENTIAL_FILE)
        .ok_or("Configure the private installation credential file.")?;
    let credential = credential(Path::new(&credential_path))?;
    let mut authorization = HeaderValue::from_str(&format!("Bearer {credential}"))
        .map_err(|_| "Could not prepare installation authentication.")?;
    authorization.set_sensitive(true);
    let payload = serde_json::to_vec(payload)
        .map_err(|_| "Could not prepare the customer installation request.")?;
    let connector = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(connector);
    let request = Request::post(format!("{approved_origin}{path}"))
        .header("authorization", authorization)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(Full::new(Bytes::from(payload)))
        .map_err(|_| "Could not prepare the customer installation request.")?;
    let response = tokio::time::timeout(Duration::from_secs(8), client.request(request))
        .await
        .map_err(|_| "Customer installation request timed out.")?
        .map_err(|_| "Could not connect to the authorized Release Hub.")?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => {
            return Err("The Release Hub did not accept the installation credential or target.")
        }
        429 => return Err("The Release Hub rate limited the installation request."),
        _ => return Err("The Release Hub did not confirm the installation request."),
    }
    let bytes = tokio::time::timeout(
        Duration::from_secs(5),
        Limited::new(response.into_body(), RESPONSE_MAX).collect(),
    )
    .await
    .map_err(|_| "Timed out reading the customer enrollment receipt.")?
    .map_err(|_| "Could not read the bounded enrollment receipt.")?
    .to_bytes();
    Ok(bytes)
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct ReportingScope {
    installation_id: String,
    lifecycle_installation_id: String,
    tenant_id: String,
    subscription_id: String,
}

fn retain_reporting_scope(
    receipt: &EnrollmentReceipt,
    tenant: &str,
    subscription: &str,
) -> Result<(), &'static str> {
    let Some(path) = std::env::var_os("FDAI_CUSTOMER_INSTALLATION_REPORT_SCOPE_FILE") else {
        return Ok(());
    };
    let path = Path::new(&path);
    let existing = path.exists().then(|| reporting_scope(path)).transpose()?;
    let lifecycle_id = std::env::var("FDAI_CUSTOMER_LIFECYCLE_INSTALLATION_ID")
        .ok()
        .or_else(|| {
            existing
                .as_ref()
                .map(|scope| scope.lifecycle_installation_id.clone())
        })
        .ok_or(
            "Enrollment reporting needs the approved local Lifecycle installation identifier.",
        )?;
    if !crate::hub_state::is_valid_installation_id(&lifecycle_id) {
        return Err("Invalid local Lifecycle installation identifier.");
    }
    let scope = ReportingScope {
        installation_id: receipt.installation_id.clone(),
        lifecycle_installation_id: lifecycle_id,
        tenant_id: target_id(tenant)?,
        subscription_id: target_id(subscription)?,
    };
    persist_reporting_scope(path, &scope)
}

fn persist_reporting_scope(path: &Path, scope: &ReportingScope) -> Result<(), &'static str> {
    if path.exists() {
        return (&reporting_scope(path)? == scope)
            .then_some(())
            .ok_or("The original reporting scope belongs to another installation.");
    }
    let bytes =
        serde_json::to_vec(&scope).map_err(|_| "Could not encode the approved reporting scope.")?;
    let temp = path.with_extension(format!("enrollment-{}.pending", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp)
        .map_err(|_| "Could not stage the approved reporting scope.")?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    drop(file);
    let installed = written.and_then(|()| std::fs::hard_link(&temp, path));
    let cleanup = std::fs::remove_file(&temp);
    match installed {
        Ok(()) => {}
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists && &reporting_scope(path)? == scope => {
        }
        Err(_) => return Err("The approved reporting scope was not retained."),
    }
    #[cfg(unix)]
    {
        let parent = path
            .parent()
            .filter(|value| !value.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| "The reporting scope directory wasn't confirmed durable.")?;
    }
    cleanup.map_err(|_| "Could not remove the temporary reporting scope.")
}

fn reporting_scope(path: &Path) -> Result<ReportingScope, &'static str> {
    let metadata =
        std::fs::metadata(path).map_err(|_| "Customer reporting scope file is unavailable.")?;
    if !metadata.is_file() || metadata.len() > 2_048 {
        return Err("The customer reporting scope must be a bounded regular file.");
    }
    let file =
        std::fs::File::open(path).map_err(|_| "Customer reporting scope file is unavailable.")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("The customer reporting scope must be readable by its owner only.");
        }
    }
    let mut buffer = Vec::new();
    file.take(2_049)
        .read_to_end(&mut buffer)
        .map_err(|_| "Could not read the customer reporting scope.")?;
    if buffer.len() > 2_048 {
        return Err("Customer reporting scope exceeds its size limit.");
    }
    let scope: ReportingScope =
        serde_json::from_slice(&buffer).map_err(|_| "Invalid customer reporting scope.")?;
    if !scope
        .installation_id
        .strip_prefix("ins-")
        .is_some_and(|value| valid_hex(value, 32))
        || !crate::hub_state::is_valid_installation_id(&scope.lifecycle_installation_id)
    {
        return Err("Invalid customer reporting installation identifiers.");
    }
    Ok(scope)
}

fn latest_verified_observation<'a>(
    plans: impl Iterator<Item = &'a crate::hub_state::PlanRecord> + Clone,
    installation_id: &str,
    now: u64,
) -> Option<(&'a str, &'a str, u64)> {
    let (plan, report) = plans
        .clone()
        .filter(|plan| plan.installation_id == installation_id)
        .filter_map(|plan| plan.reports.last().map(|report| (plan, report)))
        .max_by_key(|(plan, _)| plan.sequence)?;
    if !report.authenticated || report.exact_plan_digest.as_deref() != Some(&plan.exact_plan_digest)
    {
        return None;
    }
    let observed = canonical_report_time(&report.reported_at)?;
    if observed < now.saturating_sub(3600) || observed > now.saturating_add(60) {
        return None;
    }
    if let Some((release, digest)) = verified_applied_image(plan, report) {
        return Some((release, digest, observed));
    }
    let rollback = report.rollback_readback.as_ref()?;
    if report.outcome != "rolled-back" || report.reason_code != "health_check_failed_rolled_back" {
        return None;
    }
    // A previous verified plan must bind this exact image to the release named by the rollback.
    let known_previous = plans
        .filter(|earlier| {
            earlier.installation_id == installation_id && earlier.sequence < plan.sequence
        })
        .any(|earlier| {
            earlier.reports.last().is_some_and(|receipt| {
                verified_applied_image(earlier, receipt)
                    == Some((rollback.release_id.as_str(), rollback.image_digest.as_str()))
            })
        });
    known_previous
        .then_some((&rollback.release_id, &rollback.image_digest, observed))
        .map(|(release, digest, time)| (release.as_str(), digest.as_str(), time))
}

fn verified_applied_image<'a>(
    plan: &'a crate::hub_state::PlanRecord,
    report: &crate::hub_state::PlanReportRecord,
) -> Option<(&'a str, &'a str)> {
    if !report.authenticated
        || report.outcome != "applied"
        || report.reason_code != "verified"
        || report.exact_plan_digest.as_deref() != Some(&plan.exact_plan_digest)
    {
        return None;
    }
    let digest = plan.target_images.get("console-v1")?;
    crate::hub_catalog::is_valid_sha256_digest(digest)
        .then_some((&plan.target_release_id, digest))
        .map(|(release, digest)| (release.as_str(), digest.as_str()))
}

pub(crate) fn canonical_report_time(value: &str) -> Option<u64> {
    let bytes = value.as_bytes();
    if bytes.len() != 20
        || !bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            10 => *b == b'T',
            13 | 16 => *b == b':',
            19 => *b == b'Z',
            _ => b.is_ascii_digit(),
        })
        || &value[5..7] == "00"
        || &value[8..10] == "00"
    {
        return None;
    }
    let timestamp = crate::hub_state::parse_rfc3339_to_unix(value)?;
    (crate::hub_state::format_unix_rfc3339(timestamp) == value).then_some(timestamp)
}

pub(crate) async fn report_on_update_check(
    hub: &crate::hub_state::LifecycleHubState,
    endpoint: &str,
) -> Option<serde_json::Value> {
    let path = std::env::var_os("FDAI_CUSTOMER_INSTALLATION_REPORT_SCOPE_FILE")?;
    let result: Result<serde_json::Value, &'static str> = async {
        let scope = reporting_scope(Path::new(&path))?;
        let tenant_id = target_id(&scope.tenant_id)?;
        let subscription_id = target_id(&scope.subscription_id)?;
        let payload = {
            let data = hub
                .data
                .read()
                .map_err(|_| "Local verified workload state is unavailable.")?;
            let now = crate::hub_state::now_unix_secs();
            let Some((release_version, image_digest, observed_unix_seconds)) =
                latest_verified_observation(
                    data.plans.values(),
                    &scope.lifecycle_installation_id,
                    now,
                )
            else {
                return Ok(serde_json::json!({"state": "no_fresh_verified_workload_observation"}));
            };
            serde_json::json!({ "installation_id": scope.installation_id, "tenant_id": tenant_id,
                "subscription_id": subscription_id, "release_version": release_version,
                "image_digest": image_digest, "observed_unix_seconds": observed_unix_seconds })
        };
        let response = send(OBSERVATION_PATH, Some(endpoint), &payload).await?;
        let received_at = observation_receipt(&response)?;
        Ok(serde_json::json!({"state": "reported", "received_at": received_at}))
    }
    .await;
    Some(result.unwrap_or_else(|message| serde_json::json!({"state": "failed", "error": message})))
}

pub async fn report_install_readback(
    origin: &str,
    installation_id: &str,
    tenant: &str,
    subscription: &str,
    release_version: &str,
    digest: &str,
) -> Result<(), &'static str> {
    if !installation_id
        .strip_prefix("ins-")
        .is_some_and(|id| valid_hex(id, 32))
        || !crate::hub_catalog::is_valid_sha256_digest(digest)
    {
        return Err("Invalid installed release readback.");
    }
    let payload = serde_json::json!({ "installation_id": installation_id, "tenant_id": target_id(tenant)?,
        "subscription_id": target_id(subscription)?, "release_version": release_version,
        "image_digest": digest, "observed_unix_seconds": crate::hub_state::now_unix_secs() });
    let bytes = send(OBSERVATION_PATH, Some(origin), &payload).await?;
    observation_receipt(&bytes)?;
    Ok(())
}

fn observation_receipt(bytes: &[u8]) -> Result<String, &'static str> {
    let document: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "Invalid customer observation receipt.")?;
    document
        .get("received_at")
        .and_then(serde_json::Value::as_str)
        .filter(|raw| !raw.is_empty() && raw.len() <= 64)
        .map(str::to_owned)
        .ok_or("Invalid customer observation receipt time.")
}

pub async fn enroll_from_stdin(
    tenant: &str,
    subscription: &str,
    expected_origin: Option<&str>,
) -> Result<EnrollmentReceipt, &'static str> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Err(
            "Supply the serial on private standard input or use the Lifecycle Hub setup form.",
        );
    }
    let serial = read_bounded(stdin.lock())?;
    let receipt = enroll(&serial, tenant, subscription, expected_origin).await?;
    retain_reporting_scope(&receipt, tenant, subscription)?;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrollment_retains_exact_reporting_scope_without_rebinding(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let moment = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let path = std::env::temp_dir().join(format!(
            "fdai-scope-{}-{}.json",
            std::process::id(),
            moment.as_nanos()
        ));
        let mut scope = ReportingScope {
            installation_id: "ins-11111111111111111111111111111111".into(),
            lifecycle_installation_id: "fixture-site".into(),
            tenant_id: "11000000-0000-4000-8000-000000000001".into(),
            subscription_id: "22000000-0000-4000-8000-000000000002".into(),
        };
        persist_reporting_scope(&path, &scope)?;
        persist_reporting_scope(&path, &scope)?;
        scope.subscription_id = "33000000-0000-4000-8000-000000000003".into();
        let conflict = persist_reporting_scope(&path, &scope);
        let original = reporting_scope(&path)?;
        std::fs::remove_file(&path)?;
        assert!(conflict.is_err());
        assert_eq!(
            original.subscription_id,
            "22000000-0000-4000-8000-000000000002"
        );
        Ok(())
    }

    #[test]
    fn credential_transport_accepts_only_a_bare_https_origin() {
        assert_eq!(
            https_origin("https://registry.example.invalid/"),
            Ok(String::from("https://registry.example.invalid"))
        );
        for invalid in [
            "http://localhost",
            "https://registry.example.invalid/path",
            "https://registry.example.invalid/?query=yes",
            "https://name@registry.example.invalid",
        ] {
            assert!(https_origin(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn unconfirmed_or_unexpected_results_are_not_enrollment_receipts() {
        assert!(receipt(
            br#"{"installation_id":"ins-00000000000000000000000000000000","enrolled":true}"#
        )
        .is_ok());
        assert!(receipt(
            br#"{"installation_id":"ins-00000000000000000000000000000000","enrolled":false}"#
        )
        .is_err());
        assert!(receipt(br#"{"installation_id":"wrong","enrolled":true}"#).is_err());
    }

    #[test]
    fn update_check_reports_only_a_fresh_authenticated_readback() -> Result<(), serde_json::Error> {
        let at = "2026-12-20T01:00:00Z";
        let now = canonical_report_time(at).expect("fixture time");
        let mut plan: crate::hub_state::PlanRecord = serde_json::from_value(serde_json::json!({
            "plan_id": "plan-1", "installation_id": "site-one", "sequence": 1, "plan_type": "upgrade",
            "target_release_id": "1.2.3", "target_images": {"console-v1": format!("sha256:{}", "a".repeat(64))},
            "source_state_digest": "", "configuration_digest": "", "hub_key_id": "fixture",
            "entity_ids": [], "expires_at": at, "exact_plan_digest": "fixture-digest", "signature": "",
            "events": [], "evaluations": [], "reports": [
                {"plan_id": "plan-1", "attempt": 2, "outcome": "applied", "reason_code": "verified",
                 "exact_plan_digest": "fixture-digest", "summary": "", "reported_at": at, "received_at": at,
                 "authenticated": true}
            ]
        }))?;
        let observation = latest_verified_observation(std::iter::once(&plan), "site-one", now);
        assert_eq!(observation.map(|(release, _, _)| release), Some("1.2.3"));
        assert!(latest_verified_observation(std::iter::once(&plan), "another-site", now).is_none());
        assert!(
            latest_verified_observation(std::iter::once(&plan), "site-one", now + 3601).is_none()
        );
        plan.reports[0].authenticated = false;
        assert!(latest_verified_observation(std::iter::once(&plan), "site-one", now).is_none());
        plan.reports[0].authenticated = true;
        let mut rollback = plan.clone();
        rollback.sequence = 2;
        rollback.reports[0].outcome = "rolled-back".into();
        rollback.reports[0].reason_code = "health_check_failed_rolled_back".into();
        assert!(
            latest_verified_observation([&plan, &rollback].into_iter(), "site-one", now).is_none()
        );
        rollback.reports[0].rollback_readback = Some(crate::hub_state::VerifiedRollbackReadback {
            release_id: "1.2.3".into(),
            image_digest: format!("sha256:{}", "a".repeat(64)),
        });
        assert_eq!(
            latest_verified_observation([&plan, &rollback].into_iter(), "site-one", now)
                .map(|(release, _, _)| release),
            Some("1.2.3")
        );
        if let Some(readback) = rollback.reports[0].rollback_readback.as_mut() {
            readback.release_id = "1.2.4".into();
        }
        assert!(
            latest_verified_observation([&plan, &rollback].into_iter(), "site-one", now).is_none()
        );
        assert!(canonical_report_time("2026-01-00T01:00:00Z").is_none());
        Ok(())
    }
}
