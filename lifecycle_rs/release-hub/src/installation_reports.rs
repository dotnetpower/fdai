//! Self-reported installations: every install or update from a Release Hub reports itself here, with
//! or without a customer serial. Anyone can send a report, so a record is never proof of ownership.
//!
//! The records live in their own document next to the signed catalog. A failed or conflicting catalog
//! write stops the Hub until it restarts, and a public request must not be able to cause that.

use crate::hub_blob_store::{BlobSaveOutcome, HubBlobStore};
use crate::hub_routes::{err_resp, json_resp, read_strict_json_body};
use crate::hub_state::{
    format_unix_rfc3339, is_hex_len, is_valid_semver, is_valid_uuid, now_unix_secs, CatalogError,
    ReleaseHubState,
};
use fdai_http_runtime::axum::extract::{Request, State};
use fdai_http_runtime::axum::http::StatusCode;
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::health_code::HealthCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;

pub(crate) const PATH: &str = "/v1/installation-reports";
const BLOB_NAME: &str = "state/installation-reports.json";
const FILE_NAME: &str = "installation-reports.json";
const MAX_BODY_BYTES: usize = 1024;
const MAX_INSTALLATIONS: usize = 10_000;
const MAX_REPORTS_PER_MINUTE: u32 = 60;
const MAX_STATUS_PER_MINUTE: u32 = 60;
const MAX_SAVE_ATTEMPTS: usize = 4;
/// Sent in place of a status code when the updater could not read one from the installation.
pub(crate) const UNREAD: &str = "UNREAD";
pub(crate) const PAGE_SIZE: usize = 20;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct InstallationReport {
    /// Digest of the subscription and resource group names. It tells two installations in one
    /// subscription apart without sending the name of the resource group.
    pub installation_key: String,
    pub subscription_id: String,
    pub release_version: String,
    pub region: String,
    /// `install` or `update`.
    pub operation: String,
    pub first_reported_at: String,
    pub last_reported_at: String,
    /// Sent with the request for the release list before an update. Absent until the first one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<InstallationStatus>,
}

/// What an installation last said about its own health. Self-reported like the rest of the record.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct InstallationStatus {
    /// The last status code, and empty while none could be read.
    pub code: String,
    pub code_at: String,
    /// When the latest request came without a readable code; empty when it had one.
    pub unread_at: String,
}

#[derive(Default, Deserialize, Serialize)]
struct Document {
    installations: BTreeMap<String, InstallationReport>,
}

enum Store {
    Blob(HubBlobStore),
    File(PathBuf),
    Memory(Document),
    Unavailable,
}

struct Shared {
    store: Store,
    window_minute: u64,
    window_reports: u32,
    window_statuses: u32,
}

impl Shared {
    fn start_window(&mut self, now: u64) {
        if self.window_minute != now / 60 {
            self.window_minute = now / 60;
            self.window_reports = 0;
            self.window_statuses = 0;
        }
    }
}

pub(crate) struct InstallationReports {
    hub: Arc<ReleaseHubState>,
    shared: Mutex<Shared>,
}

fn storage_error(_: impl std::fmt::Debug) -> CatalogError {
    CatalogError::unavailable("Installation report storage is unavailable.")
}

fn decode(raw: &str) -> Result<Document, CatalogError> {
    serde_json::from_str(raw).map_err(storage_error)
}

impl Store {
    fn for_hub(hub: &ReleaseHubState) -> Self {
        match (&hub.blob_store, &hub.state_path) {
            (Ok(Some(blob)), _) => {
                blob.sibling(BLOB_NAME).map_or(Self::Unavailable, Self::Blob)
            }
            (Err(_), _) => Self::Unavailable,
            (Ok(None), Some(path)) => Self::File(path.with_file_name(FILE_NAME)),
            (Ok(None), None) => Self::Memory(Document::default()),
        }
    }

    async fn load(&self) -> Result<Document, CatalogError> {
        match self {
            Self::Blob(blob) => match blob.load_state_json().await.map_err(storage_error)? {
                Some((raw, _)) => decode(&raw),
                None => Ok(Document::default()),
            },
            // fdai-ignore: fdai-ql/rust-path-traversal reason=the path is the state file of the operator plus a fixed name, never request data
            Self::File(path) => match std::fs::read_to_string(path) {
                Ok(raw) => decode(&raw),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Document::default()),
                Err(error) => Err(storage_error(error)),
            },
            Self::Memory(document) => Ok(Document { installations: document.installations.clone() }),
            Self::Unavailable => Err(storage_error("not configured")),
        }
    }

    /// `false` means another Hub replica saved first; load again and repeat the change.
    async fn save(&mut self, document: Document) -> Result<bool, CatalogError> {
        let raw = serde_json::to_string(&document).map_err(storage_error)?;
        match self {
            Self::Blob(blob) => match blob.save_or_create_json(&raw).await.map_err(storage_error)? {
                BlobSaveOutcome::Saved { .. } => Ok(true),
                BlobSaveOutcome::Conflict => Ok(false),
            },
            Self::File(path) => {
                write_private(path, raw.as_bytes()).map_err(storage_error)?;
                Ok(true)
            }
            Self::Memory(current) => {
                *current = document;
                Ok(true)
            }
            Self::Unavailable => Err(storage_error("not configured")),
        }
    }
}

fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let temporary = path.with_extension(format!("json.tmp.{}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = options.open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    // fdai-ignore: fdai-ql/rust-path-traversal reason=the path is the state file of the operator plus a fixed name, never request data
    std::fs::rename(&temporary, path)
}

fn is_region(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn parse(body: &serde_json::Map<String, Value>, now: &str) -> Result<InstallationReport, CatalogError> {
    let field = |name: &str, valid: fn(&str) -> bool| {
        body.get(name)
            .and_then(Value::as_str)
            .filter(|value| valid(value))
            .map(String::from)
            .ok_or_else(|| CatalogError::unprocessable("Invalid installation report."))
    };
    if body.len() != 5 {
        return Err(CatalogError::unprocessable("Invalid installation report."));
    }
    Ok(InstallationReport {
        installation_key: field("installation_key", |v| is_hex_len(v, 64))?,
        subscription_id: field("subscription_id", |v| {
            is_valid_uuid(v) && v != "00000000-0000-0000-0000-000000000000"
        })?,
        release_version: field("release_version", |v| v.len() <= 80 && is_valid_semver(v))?,
        region: field("region", is_region)?,
        operation: field("operation", |v| matches!(v, "install" | "update"))?,
        first_reported_at: String::from(now),
        last_reported_at: String::from(now),
        status: None,
    })
}

/// Reads `installation` and `status` from the query of a release list request: the key and either a
/// valid status code or `UNREAD`. Anything else is `None`, because the list is answered all the same.
fn parse_status_query(query: &str) -> Option<(String, String)> {
    if query.len() > 512 {
        return None;
    }
    let (mut key, mut code) = (None, None);
    for pair in query.split('&') {
        let slot = match pair.split_once('=')? {
            ("installation", value) => (&mut key, value),
            ("status", value) => (&mut code, value),
            _ => continue,
        };
        if slot.0.replace(slot.1).is_some() {
            return None;
        }
    }
    let key = key.filter(|key| is_hex_len(key, 64))?;
    let code = code?.replace("%2B", "+");
    let code = if code == UNREAD { code } else { HealthCode::parse(&code)?.text() };
    Some((key.to_ascii_lowercase(), code))
}

/// `false` when there is nothing to store: an unknown installation, or the state that is known already.
fn apply_status(document: &mut Document, key: &str, code: &str, now: u64) -> bool {
    const REPEATED_WITHIN_SECS: u64 = 600;
    let Some(report) = document.installations.get_mut(key) else {
        return false;
    };
    // A preview and the update after it ask twice within a few minutes.
    let recent = |at: &str| at > format_unix_rfc3339(now.saturating_sub(REPEATED_WITHIN_SECS)).as_str();
    let mut status = report.status.clone().unwrap_or_default();
    if code == UNREAD {
        if recent(&status.unread_at) {
            return false;
        }
        status.unread_at = format_unix_rfc3339(now);
    } else {
        if status.code == code && status.unread_at.is_empty() && recent(&status.code_at) {
            return false;
        }
        status = InstallationStatus {
            code: String::from(code),
            code_at: format_unix_rfc3339(now),
            unread_at: String::new(),
        };
    }
    report.status = Some(status);
    true
}

/// Records the report. A known installation keeps the time of its first report.
fn apply(document: &mut Document, mut report: InstallationReport) -> Result<InstallationReport, CatalogError> {
    match document.installations.get(&report.installation_key) {
        // Someone who learns the digest still can't move the installation to another subscription.
        Some(known) if known.subscription_id != report.subscription_id => {
            return Err(CatalogError::conflict("This installation belongs to another subscription."));
        }
        Some(known) => {
            report.first_reported_at.clone_from(&known.first_reported_at);
            report.status.clone_from(&known.status);
        }
        None if document.installations.len() >= MAX_INSTALLATIONS => {
            return Err(CatalogError::unavailable(
                "Installation report capacity reached. Contact the Hub operator.",
            ));
        }
        None => {}
    }
    document.installations.insert(report.installation_key.clone(), report.clone());
    Ok(report)
}

/// One page, the latest report first, and whether another page follows.
fn page(document: Document, offset: usize) -> (Vec<InstallationReport>, usize) {
    let total = document.installations.len();
    let mut rows: Vec<_> = document.installations.into_values().collect();
    rows.sort_by(|a, b| {
        b.last_reported_at
            .cmp(&a.last_reported_at)
            .then_with(|| a.installation_key.cmp(&b.installation_key))
    });
    (rows.into_iter().skip(offset).take(PAGE_SIZE).collect(), total)
}

impl InstallationReports {
    pub(crate) fn new(hub: Arc<ReleaseHubState>) -> Self {
        let store = Store::for_hub(&hub);
        Self {
            hub,
            shared: Mutex::new(Shared { store, window_minute: 0, window_reports: 0, window_statuses: 0 }),
        }
    }

    pub(crate) async fn list(&self, offset: usize) -> Result<(Vec<InstallationReport>, usize), CatalogError> {
        let document = self.shared.lock().await.store.load().await?;
        Ok(page(document, offset))
    }

    async fn record(&self, body: &serde_json::Map<String, Value>) -> Result<InstallationReport, CatalogError> {
        let now = now_unix_secs();
        let report = parse(body, &format_unix_rfc3339(now))?;
        self.hub.require_hydrated()?;
        // Only versions that this Hub published are of interest, and it keeps made-up ones out.
        let published = self
            .hub
            .data
            .read()
            .map_err(storage_error)?
            .releases
            .get(&report.release_version)
            .is_some_and(|release| release.published_at.is_some());
        if !published {
            return Err(CatalogError::conflict("This Release Hub did not publish the reported version."));
        }
        let mut shared = self.shared.lock().await;
        shared.start_window(now);
        if shared.window_reports >= MAX_REPORTS_PER_MINUTE {
            return Err(CatalogError::new(429, "Too many installation reports. Try again later."));
        }
        shared.window_reports += 1;
        for _ in 0..MAX_SAVE_ATTEMPTS {
            let mut document = shared.store.load().await?;
            let recorded = apply(&mut document, report.clone())?;
            if shared.store.save(document).await? {
                return Ok(recorded);
            }
        }
        Err(CatalogError::unavailable("Installation reports are busy. Try again later."))
    }

    /// Keeps the status that came with a release list request. It runs after the answer, so that it can
    /// neither delay nor fail the list.
    pub(crate) fn note_status(self: &Arc<Self>, query: &str) {
        let Some((key, code)) = parse_status_query(query) else {
            return;
        };
        let reports = Arc::clone(self);
        tokio::spawn(async move {
            let Ok(_permit) = reports.hub.intake_semaphore.try_acquire() else {
                return;
            };
            if reports.record_status(&key, &code).await.is_err() {
                eprintln!("[release-hub] The status code of an installation could not be stored.");
            }
        });
    }

    async fn record_status(&self, key: &str, code: &str) -> Result<(), CatalogError> {
        let now = now_unix_secs();
        let mut shared = self.shared.lock().await;
        shared.start_window(now);
        if shared.window_statuses >= MAX_STATUS_PER_MINUTE {
            return Ok(());
        }
        shared.window_statuses += 1;
        for _ in 0..MAX_SAVE_ATTEMPTS {
            let mut document = shared.store.load().await?;
            if !apply_status(&mut document, key, code, now) || shared.store.save(document).await? {
                return Ok(());
            }
        }
        Err(CatalogError::unavailable("Installation reports are busy. Try again later."))
    }
}

pub(crate) async fn post_report(
    State(reports): State<Arc<InstallationReports>>,
    request: Request,
) -> Response {
    // A few at a time: each one rewrites the document.
    let Ok(_permit) = reports.hub.intake_semaphore.try_acquire() else {
        return err_resp(&CatalogError::new(429, "Too many requests in flight."));
    };
    let result = async {
        let (_, body) = read_strict_json_body(request, MAX_BODY_BYTES).await?;
        reports.record(&body).await
    }
    .await;
    match result {
        // The sender already knows its own report; do not return what someone else sent earlier.
        Ok(_) => json_resp(
            StatusCode::ACCEPTED,
            &json!({"recorded": true}),
            &[("cache-control", String::from("no-store"))],
            false,
        ),
        Err(error) => err_resp(&error),
    }
}

#[cfg(test)]
#[path = "installation_reports_tests.rs"]
mod tests;
