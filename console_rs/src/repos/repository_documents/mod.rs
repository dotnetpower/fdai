// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Repositories that an owner connected, and the documents that FDAI reads from them.
//!
//! The connection is read only, except for issues that a person posts when an owner allowed it. Its Markdown documents become operational documents, so the AI chat
//! finds them like an uploaded file. An owner can also let the chat look into the code. A connection never
//! allows a code scan, and it holds no token: a
//! private repository uses the token that is saved in the settings.

pub mod code;
pub mod issues;
mod reader;

use std::collections::HashMap;

pub(super) use reader::escaped as reader_escaped;
#[cfg(test)]
pub(super) use reader::tests::Fake as FakeServer;
pub use reader::{Place, Service};
use reader::{File, Reading};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::{
    db::{cell_str, DbHandle},
    mutation_auth::MutationActor,
    repos::governance,
};

const KEY: &str = "operator-state:governance:repository-connections:v1";
const MAX_CONNECTIONS: usize = 12;
/// How long a connection waits until it is read again.
const READ_EVERY_MS: i64 = 6 * 3_600_000;
const TICK: std::time::Duration = std::time::Duration::from_secs(600);
/// Documents of a repository have ids that start with this.
pub const DOCUMENT_PREFIX: &str = "repo-";

pub type Refusal = (u16, &'static str);

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewConnection {
    pub service: String,
    pub repository: String,
    pub branch: String,
    pub folder: String,
    /// Whether to use the token from the settings. Without it only public repositories can be read.
    pub with_token: bool,
    /// Whether the AI chat may look into the code for the cause of a fault.
    pub with_code: bool,
}

/// Whether a document came from a repository.
pub fn is_repository_document(doc_id: &str) -> bool {
    doc_id.starts_with(DOCUMENT_PREFIX)
}

/// Whether a connected repository holds this document. It is changed there, not in the console.
pub async fn belongs_to_repository(db: &DbHandle, doc_id: &str) -> bool {
    is_repository_document(doc_id)
        && load(db).await.map_or(true, |all| all.values().any(|one| files_of(one).any(|file| file["doc_id"] == doc_id)))
}

pub fn now_ms() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

/// One write at a time: the connections are one record.
fn write_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn load(db: &DbHandle) -> Result<Map<String, Value>, Refusal> {
    let sql = format!("SELECT value::text FROM state_kv WHERE key = '{KEY}'");
    let found = db.query_readonly(&sql).await.map_err(|_| (503, "repositories_unreadable"))?;
    let Some(row) = found.rows.first() else { return Ok(Map::new()) };
    let saved: Value = serde_json::from_str(&cell_str(row, 0)).map_err(|_| (503, "repositories_unreadable"))?;
    Ok(saved["connections"].as_object().cloned().unwrap_or_default())
}

async fn store(db: &DbHandle, all: &Map<String, Value>, actor: &str, action: &str, id: &str, at_ms: i64) -> Result<(), Refusal> {
    let record = json!({ "schema_version": "1.0.0", "connections": all }).to_string();
    let once = format!("{action}:{id}:{at_ms}");
    db.execute_audited_kv_mutation(KEY, &record, actor, action, &once)
        .await
        .map(|_| ())
        .map_err(|_| (503, "repository_not_saved"))
}

/// Everything the screens show. `connections` is `null` when it could not be read.
pub async fn overview(db: &DbHandle) -> Value {
    let connections = load(db).await.ok().map(|all| all.into_iter().map(|(_, one)| one).collect::<Vec<_>>());
    let tokens: Map<String, Value> =
        Service::ALL.iter().map(|service| (service.id().to_string(), json!(service.token().is_some()))).collect();
    json!({ "connections": connections, "tokens": tokens, "read_every_hours": READ_EVERY_MS / 3_600_000 })
}

fn short_hash(text: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(text.as_bytes()).chars().take(10).collect()
}

fn place_of(saved: &Value) -> Result<Place, &'static str> {
    let text = |key: &str| saved[key].as_str().unwrap_or_default();
    Place::parse(text("service"), text("repository"), text("branch"), text("folder"))
}

/// The first heading of a document, or its file name.
fn title_of(file: &File) -> String {
    let heading = file.text.as_deref().unwrap_or_default().lines().take(40).find_map(|line| line.trim().strip_prefix("# "));
    let name = file.path.rsplit('/').next().unwrap_or(&file.path);
    let name = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    heading.map(str::trim).filter(|title| !title.is_empty()).unwrap_or(name).chars().take(160).collect()
}

async fn read_place(place: &Place, base: &str, with_token: bool, saved: &Value) -> Result<Reading, &'static str> {
    let token = if with_token { Some(place.service.token().ok_or("repository_token_missing")?) } else { None };
    let known: HashMap<String, String> = files_of(saved)
        .filter_map(|file| Some((file["path"].as_str()?.to_string(), file["version"].as_str()?.to_string())))
        .collect();
    reader::read(place, base, token.as_deref(), &known).await
}

fn files_of(saved: &Value) -> impl Iterator<Item = &Value> {
    saved["files"].as_array().into_iter().flatten()
}

/// Stores the documents that changed and removes the ones that are gone. Returns the list to keep.
async fn keep_documents(db: &DbHandle, id: &str, place: &Place, saved: &Value, reading: &Reading, actor: &str, at_ms: i64) -> Result<Vec<Value>, Refusal> {
    let mut files = Vec::new();
    for file in &reading.files {
        let before = files_of(saved).find(|old| old["path"] == file.path.as_str());
        let Some(text) = &file.text else {
            files.extend(before.cloned());
            continue;
        };
        let doc_id = format!("{DOCUMENT_PREFIX}{}-{}", id.trim_start_matches(DOCUMENT_PREFIX), short_hash(&file.path));
        let title = title_of(file);
        let note = format!("{} · {}", place.repository, reading.commit.chars().take(7).collect::<String>());
        governance::save_connected_document(db, &doc_id, &title, &file.path, text, &note, "repository", actor, &format!("{doc_id}:{at_ms}"))
            .await
            .map_err(|(status, why)| match why["code"].as_str() {
                Some("document_limit_reached") => (409, "repository_document_limit"),
                _ => (status, "repository_not_saved"),
            })?;
        files.push(json!({ "path": file.path, "version": file.version, "doc_id": doc_id, "title": title }));
    }
    let gone = files_of(saved).filter(|old| !files.iter().any(|file| file["doc_id"] == old["doc_id"]));
    remove_documents(db, gone, actor, at_ms).await?;
    Ok(files)
}

async fn remove_documents(db: &DbHandle, files: impl Iterator<Item = &Value>, actor: &str, at_ms: i64) -> Result<(), Refusal> {
    for doc_id in files.filter_map(|file| file["doc_id"].as_str()) {
        match governance::delete_operational_document(db, doc_id, actor, &format!("{doc_id}:gone:{at_ms}")).await {
            // Somebody deleted it already.
            Ok(_) | Err((404, _)) => {}
            Err((status, _)) => return Err((status, "repository_not_saved")),
        }
    }
    Ok(())
}

fn read_entry(mut saved: Value, reading: &Reading, files: Vec<Value>, at_ms: i64) -> Value {
    saved["read_branch"] = json!(reading.branch);
    saved["commit_sha"] = json!(reading.commit);
    saved["left_out"] = json!(reading.left_out);
    saved["files"] = json!(files);
    saved["read_at_ms"] = json!(at_ms);
    saved["tried_at_ms"] = json!(at_ms);
    saved["failure"] = Value::Null;
    saved
}

/// Connects a repository. It is read first, so a connection that does not work is never stored.
pub async fn connect(db: &DbHandle, form: &NewConnection, actor: &MutationActor, at_ms: i64) -> Result<Value, Refusal> {
    connect_at(db, form, actor, at_ms, None).await
}

async fn connect_at(db: &DbHandle, form: &NewConnection, actor: &MutationActor, at_ms: i64, base: Option<&str>) -> Result<Value, Refusal> {
    let place = Place::parse(&form.service, &form.repository, &form.branch, &form.folder).map_err(|code| (400, code))?;
    if !db.mutations_allowed() {
        return Err((403, "console_may_not_write"));
    }
    let _one_at_a_time = write_lock().lock().await;
    let mut all = load(db).await?;
    let name = format!("{}/{}@{}:{}", place.service.id(), place.repository.to_lowercase(), place.branch, place.folder);
    let id = format!("{DOCUMENT_PREFIX}{}", short_hash(&name));
    if all.contains_key(&id) {
        return Err((409, "repository_already_connected"));
    }
    if all.len() >= MAX_CONNECTIONS {
        return Err((409, "repository_connection_limit"));
    }
    let base = base.map_or_else(|| place.service.address(), str::to_string);
    let reading = read_place(&place, &base, form.with_token, &Value::Null).await.map_err(|code| (422, code))?;
    if reading.files.is_empty() && !form.with_code {
        return Err((422, "repository_no_documents"));
    }
    let files = match keep_documents(db, &id, &place, &Value::Null, &reading, &actor.id, at_ms).await {
        Ok(files) => files,
        Err(refusal) => {
            // Take back what was stored before the failure, because no connection would own it.
            let stored: Vec<Value> = reading.files.iter()
                .map(|file| json!({ "doc_id": format!("{id}-{}", short_hash(&file.path)) }))
                .collect();
            let _ = remove_documents(db, stored.iter(), &actor.id, at_ms).await;
            return Err(refusal);
        }
    };
    let entry = json!({
        "id": id, "service": place.service.id(), "repository": place.repository, "branch": place.branch,
        "folder": place.folder, "with_token": form.with_token, "with_code": form.with_code, "connected_at_ms": at_ms,
        "connected_by": actor.name.as_deref().unwrap_or(&actor.id),
    });
    let entry = read_entry(entry, &reading, files, at_ms);
    all.insert(id.clone(), entry.clone());
    store(db, &all, &actor.id, "governance.repositories.connect", &id, at_ms).await?;
    Ok(entry)
}

/// Reads a connected repository again. A failed reading keeps the stored documents and says why.
pub async fn read_again(db: &DbHandle, id: &str, actor: &str, at_ms: i64) -> Result<Value, Refusal> {
    read_again_at(db, id, actor, at_ms, None).await
}

async fn read_again_at(db: &DbHandle, id: &str, actor: &str, at_ms: i64, base: Option<&str>) -> Result<Value, Refusal> {
    if !db.mutations_allowed() {
        return Err((403, "console_may_not_write"));
    }
    let _one_at_a_time = write_lock().lock().await;
    let mut all = load(db).await?;
    let saved = all.get(id).cloned().ok_or((404, "repository_connection_unknown"))?;
    let place = place_of(&saved).map_err(|code| (422, code))?;
    let base = base.map_or_else(|| place.service.address(), str::to_string);
    let entry = match read_place(&place, &base, saved["with_token"] == true, &saved).await {
        Ok(reading) => {
            let files = keep_documents(db, id, &place, &saved, &reading, actor, at_ms).await?;
            read_entry(saved, &reading, files, at_ms)
        }
        Err(code) => {
            let mut failed = saved;
            failed["failure"] = json!(code);
            failed["tried_at_ms"] = json!(at_ms);
            failed
        }
    };
    all.insert(id.to_string(), entry.clone());
    store(db, &all, actor, "governance.repositories.read", id, at_ms).await?;
    Ok(entry)
}

/// What an owner allows for one connection beside the reading of documents.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Right {
    /// The AI chat may look into the code.
    Code,
    /// People may post an answer there as a new issue or work item.
    Issues,
}

/// Gives one right to a connection, or takes it back.
pub async fn allow(db: &DbHandle, id: &str, right: Right, allowed: bool, actor: &str, at_ms: i64) -> Result<Value, Refusal> {
    if !db.mutations_allowed() {
        return Err((403, "console_may_not_write"));
    }
    let _one_at_a_time = write_lock().lock().await;
    let mut all = load(db).await?;
    let saved = all.get_mut(id).ok_or((404, "repository_connection_unknown"))?;
    let has_token = saved["service"].as_str().and_then(Service::parse).is_some_and(|service| service.token().is_some());
    if right == Right::Issues && allowed && !has_token {
        return Err((422, "repository_token_missing"));
    }
    let (key, action) = match (right, allowed) {
        (Right::Code, true) => ("with_code", "governance.repositories.allow_code"),
        (Right::Code, false) => ("with_code", "governance.repositories.end_code"),
        (Right::Issues, true) => ("with_issues", "governance.repositories.allow_issues"),
        (Right::Issues, false) => ("with_issues", "governance.repositories.end_issues"),
    };
    saved[key] = json!(allowed);
    let entry = saved.clone();
    store(db, &all, actor, action, id, at_ms).await?;
    Ok(entry)
}

/// Ends a connection and removes its documents. The repository itself is not touched.
pub async fn disconnect(db: &DbHandle, id: &str, actor: &str, at_ms: i64) -> Result<Value, Refusal> {
    if !db.mutations_allowed() {
        return Err((403, "console_may_not_write"));
    }
    let _one_at_a_time = write_lock().lock().await;
    let mut all = load(db).await?;
    let saved = all.remove(id).ok_or((404, "repository_connection_unknown"))?;
    remove_documents(db, files_of(&saved), actor, at_ms).await?;
    store(db, &all, actor, "governance.repositories.disconnect", id, at_ms).await?;
    Ok(json!({ "id": id, "removed_documents": files_of(&saved).count() }))
}

fn is_due(saved: &Value, at_ms: i64) -> bool {
    at_ms - saved["tried_at_ms"].as_i64().unwrap_or(0) >= READ_EVERY_MS
}

/// Reads every connected repository again a few times a day.
pub fn spawn_repository_reader(db: DbHandle) {
    if !db.is_configured() || !db.mutations_allowed() {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(TICK).await;
            if !crate::shared_work::is_mine() {
                continue;
            }
            let due: Vec<String> = load(&db).await.unwrap_or_default().into_iter()
                .filter(|(_, saved)| is_due(saved, now_ms()))
                .map(|(id, _)| id)
                .collect();
            for id in due {
                if let Err((_, code)) = read_again(&db, &id, "system:repository-reader", now_ms()).await {
                    eprintln!("Repository documents were not refreshed: {code}");
                }
            }
        }
    });
}

#[cfg(test)]
#[path = "pg_tests.rs"]
mod pg_tests;
