// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Documents of other places that an owner connected: web pages, Notion, Confluence and SharePoint.
//!
//! FDAI only reads them. Each document becomes an operational document, so the AI chat finds it like an uploaded
//! file, and an answer can name the original. A sign-in stays in the encrypted settings; SharePoint is read with
//! the identity of the Console.

mod fetch;
mod html;
mod services;

use std::collections::HashMap;

use fdai_contracts::runtime_settings;
use fdai_http_runtime::{
    base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _},
    mcp_client::steers_the_model,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
pub use services::{Kind, Place};
use services::{Known, Reading};

use crate::{
    db::{cell_str, DbHandle},
    mutation_auth::MutationActor,
    repos::governance,
};

const KEY: &str = "operator-state:governance:document-sources:v1";
const MAX_SOURCES: usize = 12;
const READ_EVERY_MS: i64 = 6 * 3_600_000;
const TICK: std::time::Duration = std::time::Duration::from_secs(660);
/// Documents of these places have ids that start with this.
const DOCUMENT_PREFIX: &str = "src-";

pub const NOTION_TOKEN: &str = "FDAI_DOCUMENTS_NOTION_TOKEN";
pub const CONFLUENCE_SIGN_IN: &str = "FDAI_DOCUMENTS_CONFLUENCE_SIGN_IN";
pub const CONFLUENCE_URL: &str = "FDAI_DOCUMENTS_CONFLUENCE_URL";

pub type Refusal = (u16, &'static str);

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewSource {
    pub kind: String,
    pub address: String,
    pub folder: String,
    pub below: bool,
    /// A token, or `mail:token` for Confluence. Empty uses the saved one.
    pub sign_in: String,
}

/// A place that was read and can be connected now.
#[derive(Debug)]
pub struct Looked {
    place: Place,
    reading: Reading,
    /// The settings to save before the place is connected.
    pub settings: Vec<(&'static str, String)>,
}

/// Whether a document came from one of these places. It is changed there, not in the console.
pub fn is_outside_document(doc_id: &str) -> bool {
    doc_id.starts_with(DOCUMENT_PREFIX)
}

/// Whether a connected place holds this document. What an ended connection left behind can be changed and deleted.
pub async fn belongs_to_source(db: &DbHandle, doc_id: &str) -> bool {
    is_outside_document(doc_id) && load(db).await.map_or(true, |all| all.values().any(|one| documents_of(one).any(|doc| doc["doc_id"] == doc_id)))
}

fn setting(name: &str) -> Option<String> {
    runtime_settings::var(name).ok().map(|value| value.trim().to_string()).filter(|value| !value.is_empty())
}

/// The settings that hold the sign-in of a kind. They go when its last source goes.
pub fn settings_of(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Notion => &[NOTION_TOKEN],
        Kind::Confluence => &[CONFLUENCE_SIGN_IN, CONFLUENCE_URL],
        Kind::Web | Kind::SharePoint => &[],
    }
}

async fn graph_token() -> Result<String, &'static str> {
    let adapter = fdai_adapter_cloud::KeylessAzureAdapter::try_new(None).map_err(|_| "source_azure_sign_in_failed")?;
    adapter.acquire_bearer_token("https://graph.microsoft.com", None).await.map_err(|_| "source_azure_sign_in_failed")
}

/// The object id of the identity that a token belongs to. Only for the screen.
fn identity_of(token: &str) -> Option<String> {
    let claims = URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?).ok()?;
    let claims: Value = serde_json::from_slice(&claims).ok()?;
    claims["oid"].as_str().filter(|id| id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).map(String::from)
}

/// The sign-in for a place. A saved one never goes to another site than the one it was entered for.
fn saved_sign_in(place: &Place, known: impl Fn(&str) -> Option<String>) -> Result<String, &'static str> {
    match place.kind {
        Kind::Web => Ok(String::new()),
        Kind::Notion => known(NOTION_TOKEN).ok_or("source_sign_in_missing"),
        Kind::Confluence => {
            let is_same = known(CONFLUENCE_URL).is_some_and(|url| url.trim_end_matches('/').eq_ignore_ascii_case(&format!("https://{}", place.host)));
            known(CONFLUENCE_SIGN_IN).filter(|_| is_same).ok_or("source_sign_in_missing")
        }
        Kind::SharePoint => Err("source_azure_sign_in_failed"),
    }
}

async fn sign_in_for(place: &Place) -> Result<String, &'static str> {
    if place.kind == Kind::SharePoint { graph_token().await } else { saved_sign_in(place, setting) }
}

/// What a person typed as the sign-in, and the settings that keep it.
fn typed_sign_in(place: &Place, typed: &str) -> Result<Option<(String, Vec<(&'static str, String)>)>, &'static str> {
    let typed = typed.trim();
    if typed.is_empty() || settings_of(place.kind).is_empty() {
        return Ok(None);
    }
    let is_fine = typed.len() <= 1000 && typed.bytes().all(|b| b.is_ascii_graphic());
    let has_both = typed.split_once(':').is_some_and(|(mail, token)| mail.contains('@') && !token.is_empty());
    if !is_fine || (place.kind == Kind::Confluence && !has_both) {
        return Err("source_sign_in_invalid");
    }
    let settings = match place.kind {
        Kind::Confluence => vec![(CONFLUENCE_SIGN_IN, typed.to_string()), (CONFLUENCE_URL, format!("https://{}", place.host))],
        _ => vec![(NOTION_TOKEN, typed.to_string())],
    };
    Ok(Some((typed.to_string(), settings)))
}

/// One write at a time: the sources are one record.
fn write_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

async fn load(db: &DbHandle) -> Result<Map<String, Value>, Refusal> {
    let found = db.query_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{KEY}'")).await.map_err(|_| (503, "sources_unreadable"))?;
    let Some(row) = found.rows.first() else { return Ok(Map::new()) };
    let saved: Value = serde_json::from_str(&cell_str(row, 0)).map_err(|_| (503, "sources_unreadable"))?;
    Ok(saved["sources"].as_object().cloned().unwrap_or_default())
}

async fn store(db: &DbHandle, all: &Map<String, Value>, actor: &str, action: &str, id: &str, at_ms: i64) -> Result<(), Refusal> {
    let record = json!({ "schema_version": "1.0.0", "sources": all }).to_string();
    db.execute_audited_kv_mutation(KEY, &record, actor, action, &format!("{action}:{id}:{at_ms}")).await.map(|_| ()).map_err(|_| (503, "source_not_saved"))
}

/// Everything the screen shows. `sources` is `null` when it could not be read.
pub async fn overview(db: &DbHandle) -> Value {
    let sources = load(db).await.ok().map(|all| all.into_iter().map(|(_, one)| one).collect::<Vec<_>>());
    json!({
        "sources": sources,
        "saved": { "notion": setting(NOTION_TOKEN).is_some(), "confluence": setting(CONFLUENCE_URL).filter(|_| setting(CONFLUENCE_SIGN_IN).is_some()) },
        "read_every_hours": READ_EVERY_MS / 3_600_000,
    })
}

/// The original of each stored document: its address, and when it was read last.
pub async fn originals(db: &DbHandle) -> HashMap<String, (String, i64)> {
    let all = load(db).await.unwrap_or_default();
    all.values()
        .flat_map(|source| documents_of(source).map(|doc| (doc, source["read_at_ms"].as_i64().unwrap_or(0))))
        .filter_map(|(doc, at)| Some((doc["doc_id"].as_str()?.to_string(), (doc["link"].as_str().filter(|link| link.starts_with("https://"))?.to_string(), at))))
        .collect()
}

fn documents_of(saved: &Value) -> impl Iterator<Item = &Value> {
    saved["documents"].as_array().into_iter().flatten()
}

fn known_of(saved: &Value) -> Known {
    documents_of(saved).filter_map(|doc| Some((doc["key"].as_str()?.to_string(), doc["version"].as_str()?.to_string()))).collect()
}

fn short_hash(text: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(text.as_bytes()).chars().take(10).collect()
}

fn id_of(place: &Place) -> String {
    format!("{DOCUMENT_PREFIX}{}", short_hash(&format!("{}:{}{}:{}", place.kind.id(), place.host, place.path, place.folder)))
}

async fn remove_documents(db: &DbHandle, gone: impl Iterator<Item = &Value>, actor: &str, at_ms: i64) -> Result<(), Refusal> {
    for doc_id in gone.filter_map(|doc| doc["doc_id"].as_str()) {
        match governance::delete_operational_document(db, doc_id, actor, &format!("{doc_id}:gone:{at_ms}")).await {
            // Somebody deleted it already.
            Ok(_) | Err((404, _)) => {}
            Err((status, _)) => return Err((status, "source_not_saved")),
        }
    }
    Ok(())
}

/// The text without the lines that try to steer the AI, or `None` when such an order is spread over several lines.
fn without_orders(text: &str) -> Option<String> {
    if !steers_the_model(text) {
        return Some(text.to_string());
    }
    let left: Vec<&str> = text.lines().filter(|line| !steers_the_model(line)).collect();
    Some(left.join("\n")).filter(|left| !left.trim().is_empty() && !steers_the_model(left))
}

/// What is stored after a reading, and why it is not all of it.
struct Kept {
    documents: Vec<Value>,
    refused: usize,
    stopped: Option<Refusal>,
}

/// Removes the documents that are gone and stores the ones that changed.
async fn keep_documents(db: &DbHandle, id: &str, name: &str, saved: &Value, reading: &Reading, actor: &str, at_ms: i64) -> Kept {
    let mut kept = Kept { documents: Vec::new(), refused: 0, stopped: None };
    let (still, gone): (Vec<&Value>, Vec<&Value>) = documents_of(saved).partition(|old| reading.pages.iter().any(|page| old["key"] == page.key.as_str()));
    // First, so that new ones find room.
    if let Err(refusal) = remove_documents(db, gone.iter().copied(), actor, at_ms).await {
        kept.documents = documents_of(saved).cloned().collect();
        kept.stopped = Some(refusal);
        return kept;
    }
    for page in &reading.pages {
        let before = still.iter().find(|old| old["key"] == page.key.as_str());
        let doc_id = format!("{id}-{}", short_hash(&page.key));
        let title: String = page.title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
        let entry = json!({ "key": page.key, "version": page.version, "doc_id": doc_id, "title": title, "link": page.link });
        let is_same = before.is_some_and(|old| old["version"] == page.version.as_str());
        let Some(text) = page.text.as_ref().filter(|_| !is_same) else {
            kept.documents.push(entry);
            continue;
        };
        if kept.stopped.is_some() {
            kept.documents.extend(before.map(|old| (*old).clone()));
            continue;
        }
        // Anybody who writes there could try to give orders to the AI.
        let Some(text) = without_orders(text).filter(|_| !steers_the_model(&title)) else {
            kept.refused += 1;
            kept.documents.extend(before.map(|old| (*old).clone()));
            continue;
        };
        let done = governance::save_connected_document(db, &doc_id, &title, &page.link, &text, name, "outside", actor, &format!("{doc_id}:{at_ms}")).await;
        match done {
            Ok(_) => kept.documents.push(entry),
            Err((status, why)) => {
                match (status, why["code"].as_str()) {
                    (_, Some("document_limit_reached")) => kept.stopped = Some((409, "source_document_limit")),
                    // This one is not taken. The others are.
                    (400 | 413 | 422, _) => kept.refused += 1,
                    _ => kept.stopped = Some((status, "source_not_saved")),
                }
                kept.documents.extend(before.map(|old| (*old).clone()));
            }
        }
    }
    kept
}

fn read_entry(mut saved: Value, reading: &Reading, kept: Kept, at_ms: i64) -> Value {
    saved["name"] = json!(reading.name.trim());
    saved["left_out"] = json!(reading.left_out + kept.refused);
    saved["more"] = json!(reading.more);
    saved["documents"] = json!(kept.documents);
    saved["read_at_ms"] = json!(at_ms);
    saved["tried_at_ms"] = json!(at_ms);
    saved["failure"] = json!(kept.stopped.map(|(_, code)| code));
    saved
}

/// Reads a place that a person wants to connect. Nothing is stored yet.
pub async fn look(db: &DbHandle, form: &NewSource) -> Result<Looked, Refusal> {
    look_at(db, form, None).await
}

async fn look_at(db: &DbHandle, form: &NewSource, instead: Option<&str>) -> Result<Looked, Refusal> {
    let place = Place::parse(&form.kind, &form.address, &form.folder, form.below).map_err(|code| (400, code))?;
    let typed = typed_sign_in(&place, &form.sign_in).map_err(|code| (400, code))?;
    if !db.mutations_allowed() {
        return Err((403, "console_may_not_write"));
    }
    let all = load(db).await?;
    if !all.contains_key(&id_of(&place)) && all.len() >= MAX_SOURCES {
        return Err((409, "source_limit"));
    }
    let (sign_in, settings) = match typed {
        Some(typed) => typed,
        None => (sign_in_for(&place).await.map_err(|code| (422, code))?, Vec::new()),
    };
    let reading = services::read(&place, &sign_in, instead, &Known::new()).await.map_err(|code| (422, code))?;
    Ok(Looked { place, reading, settings })
}

/// Who has to get the right when SharePoint refuses: the identity of the Console.
pub async fn reader_identity() -> Option<String> {
    graph_token().await.ok().as_deref().and_then(identity_of)
}

/// Connects a place that was read. One that is connected already is only renewed.
pub async fn connect(db: &DbHandle, looked: &Looked, actor: &MutationActor, at_ms: i64) -> Result<Value, Refusal> {
    let (place, reading) = (&looked.place, &looked.reading);
    let _one_at_a_time = write_lock().lock().await;
    let mut all = load(db).await?;
    let id = id_of(place);
    let before = all.get(&id).cloned().unwrap_or(Value::Null);
    if before.is_null() && all.len() >= MAX_SOURCES {
        return Err((409, "source_limit"));
    }
    let kept = keep_documents(db, &id, &name_of(place, reading), &before, reading, &actor.id, at_ms).await;
    if before.is_null() && (kept.stopped.is_some() || kept.documents.is_empty()) {
        // Take back what was stored before the failure, because no source would own it.
        let _ = remove_documents(db, kept.documents.iter(), &actor.id, at_ms).await;
        return Err(kept.stopped.unwrap_or((422, "source_empty")));
    }
    let entry = json!({
        "id": id, "kind": place.kind.id(), "address": place.address(), "folder": place.folder, "below": place.below,
        "connected_at_ms": before["connected_at_ms"].as_i64().unwrap_or(at_ms),
        "connected_by": before["connected_by"].as_str().unwrap_or(actor.name.as_deref().unwrap_or(&actor.id)),
    });
    let entry = read_entry(entry, reading, kept, at_ms);
    all.insert(id.clone(), entry.clone());
    store(db, &all, &actor.id, "governance.document_sources.connect", &id, at_ms).await?;
    Ok(entry)
}

fn name_of(place: &Place, reading: &Reading) -> String {
    let name = if reading.name.trim().is_empty() { place.address() } else { reading.name.trim().to_string() };
    name.chars().take(160).collect()
}

/// Reads a connected place again. A failed reading keeps the stored documents and says why.
pub async fn read_again(db: &DbHandle, id: &str, actor: &str, at_ms: i64) -> Result<Value, Refusal> {
    read_again_at(db, id, actor, at_ms, None).await
}

async fn read_again_at(db: &DbHandle, id: &str, actor: &str, at_ms: i64, instead: Option<(&str, &str)>) -> Result<Value, Refusal> {
    if !db.mutations_allowed() {
        return Err((403, "console_may_not_write"));
    }
    let saved = load(db).await?.remove(id).ok_or((404, "source_unknown"))?;
    let text = |key: &str| saved[key].as_str().unwrap_or_default();
    let place = Place::parse(text("kind"), text("address"), text("folder"), saved["below"] == true).map_err(|code| (422, code))?;
    let read = async {
        let sign_in = match instead {
            Some((_, sign_in)) => sign_in.to_string(),
            None => sign_in_for(&place).await?,
        };
        services::read(&place, &sign_in, instead.map(|(base, _)| base), &known_of(&saved)).await
    }
    .await;

    // Reading can take minutes, so it does not hold up the others. What changed in the meantime counts.
    let _one_at_a_time = write_lock().lock().await;
    let mut all = load(db).await?;
    let now = all.get(id).cloned().ok_or((404, "source_unknown"))?;
    if now["read_at_ms"] != saved["read_at_ms"] {
        return Ok(now);
    }
    let entry = match read {
        Ok(reading) => {
            let kept = keep_documents(db, id, &name_of(&place, &reading), &now, &reading, actor, at_ms).await;
            read_entry(now, &reading, kept, at_ms)
        }
        Err(code) => {
            let mut failed = now;
            failed["failure"] = json!(code);
            failed["tried_at_ms"] = json!(at_ms);
            failed
        }
    };
    all.insert(id.to_string(), entry.clone());
    store(db, &all, actor, "governance.document_sources.read", id, at_ms).await?;
    Ok(entry)
}

/// Ends a connection and removes its documents. Also answers the kind when no other source of it is left.
pub async fn disconnect(db: &DbHandle, id: &str, actor: &str, at_ms: i64) -> Result<(Value, Option<Kind>), Refusal> {
    if !db.mutations_allowed() {
        return Err((403, "console_may_not_write"));
    }
    let _one_at_a_time = write_lock().lock().await;
    let mut all = load(db).await?;
    let saved = all.remove(id).ok_or((404, "source_unknown"))?;
    remove_documents(db, documents_of(&saved), actor, at_ms).await?;
    store(db, &all, actor, "governance.document_sources.disconnect", id, at_ms).await?;
    let is_last = !all.values().any(|other| other["kind"] == saved["kind"]);
    let kind = saved["kind"].as_str().and_then(Kind::parse).filter(|_| is_last);
    Ok((json!({ "id": id, "removed_documents": documents_of(&saved).count() }), kind))
}

fn is_due(saved: &Value, at_ms: i64) -> bool {
    at_ms - saved["tried_at_ms"].as_i64().unwrap_or(0) >= READ_EVERY_MS
}

/// Reads every connected place again a few times a day.
pub fn spawn_document_reader(db: DbHandle) {
    if !db.is_configured() || !db.mutations_allowed() {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(TICK).await;
            if !crate::shared_work::is_mine() {
                continue;
            }
            let now = crate::repos::repository_documents::now_ms;
            let due: Vec<String> = load(&db).await.unwrap_or_default().into_iter().filter(|(_, saved)| is_due(saved, now())).map(|(id, _)| id).collect();
            for id in due {
                if let Err((_, code)) = read_again(&db, &id, "system:document-reader", now()).await {
                    eprintln!("Outside documents were not refreshed: {code}");
                }
            }
        }
    });
}

#[cfg(test)]
#[path = "pg_tests.rs"]
mod pg_tests;
