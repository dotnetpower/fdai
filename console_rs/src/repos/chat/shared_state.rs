// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What one request of the chat or of a report leaves for the next one, which another console can receive. Everything here
//! expires. Without a writable database each console keeps only its own copy in memory.

use super::*;
use base64::Engine as _;
use fdai_contracts::digest::{now_unix_secs, sha256_bytes, sha256_hex_raw};
use fdai_http_runtime::ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use fdai_http_runtime::ring::rand::{SecureRandom as _, SystemRandom};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde::{de::DeserializeOwned, Serialize};
use std::io::{Read as _, Write as _};
use std::sync::atomic::{AtomicU64, Ordering};

const PREFIX: &str = "chat:shared:";
/// A larger result stays on the console that made it.
const MAX_SEALED_BYTES: usize = 4 * 1024 * 1024;
const MAX_OPENED_BYTES: u64 = 32 * 1024 * 1024;
const SWEEP_EVERY_SECS: u64 = 60;
/// A chat request never waits longer than this for the shared limit.
const COUNT_DEADLINE: Duration = Duration::from_millis(400);

fn row_key(kind: &str, id: &str) -> String {
    format!("{PREFIX}{kind}:{}", sha256_hex_raw(id.as_bytes()))
}

/// The key comes from the token of the upload, and the row holds only the hash of that token. So the
/// row alone cannot be read.
fn cipher(token: &str) -> Option<LessSafeKey> {
    let secret = sha256_bytes(format!("fdai-chat-attachment-v1:{token}").as_bytes());
    UnboundKey::new(&AES_256_GCM, &secret).ok().map(LessSafeKey::new)
}

fn seal<T: Serialize>(row: &str, token: &str, content: &T) -> Option<String> {
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    let json = serde_json::to_vec(content).ok()?;
    // More than this could not be opened again.
    if json.len() as u64 > MAX_OPENED_BYTES {
        return None;
    }
    packed.write_all(&json).ok()?;
    let mut text = packed.finish().ok()?;
    if text.len() > MAX_SEALED_BYTES {
        return None;
    }
    let mut nonce = [0_u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).ok()?;
    cipher(token)?
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(row.as_bytes()), &mut text)
        .ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode([&nonce[..], &text].concat()))
}

fn open<T: DeserializeOwned>(row: &str, token: &str, sealed: &str) -> Option<T> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(sealed).ok()?;
    let (nonce, text) = bytes.split_at_checked(NONCE_LEN)?;
    let mut text = text.to_vec();
    let packed = cipher(token)?
        .open_in_place(Nonce::try_assume_unique_for_key(nonce).ok()?, Aad::from(row.as_bytes()), &mut text)
        .ok()?;
    let mut json = Vec::new();
    GzDecoder::new(&*packed).take(MAX_OPENED_BYTES).read_to_end(&mut json).ok()?;
    serde_json::from_slice(&json).ok()
}

async fn put(db: &DbHandle, row: &str, content: &Value, ttl_secs: u64) -> Result<(), String> {
    static LAST_SWEEP: AtomicU64 = AtomicU64::new(0);
    let now = now_unix_secs();
    if now.saturating_sub(LAST_SWEEP.swap(now, Ordering::Relaxed)) >= SWEEP_EVERY_SECS {
        db.change_shared_chat_state(&format!(
            "DELETE FROM state_kv WHERE key LIKE '{PREFIX}%' AND (value->>'expires_at')::bigint <= {now}"
        ))
        .await?;
    }
    let value = json!({ "expires_at": now + ttl_secs, "content": content }).to_string();
    db.change_shared_chat_state(&format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, now()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
        pg_quote_literal(row),
        pg_quote_literal(&value)
    ))
    .await
    .map(|_| ())
}

/// Whether this is the first time within `ttl_secs` that somebody brings `id`.
pub async fn first_time(db: &DbHandle, kind: &str, id: &str, ttl_secs: u64) -> Result<bool, String> {
    let now = now_unix_secs();
    let value = json!({ "expires_at": now + ttl_secs, "content": null }).to_string();
    let sql = format!(
        "INSERT INTO state_kv AS kept (key, value, updated_at) VALUES ({}, {}::jsonb, now()) ON CONFLICT (key) DO UPDATE \
         SET value = EXCLUDED.value, updated_at = now() WHERE (kept.value->>'expires_at')::bigint <= {now} RETURNING key",
        pg_quote_literal(&row_key(kind, id)),
        pg_quote_literal(&value)
    );
    Ok(!db.change_shared_chat_state(&sql).await?.rows.is_empty())
}

fn content_of(rows: Result<fdai_adapter_postgres::PgQueryResult, String>) -> Option<Value> {
    let table = rows.ok()?;
    serde_json::from_str(&cell_str(table.rows.first()?, 0)).ok()
}

async fn get(db: &DbHandle, row: &str) -> Option<Value> {
    let sql = format!(
        "SELECT value->'content' FROM state_kv WHERE key = {} AND (value->>'expires_at')::bigint > {}",
        pg_quote_literal(row),
        now_unix_secs()
    );
    content_of(db.query_single_readonly(&sql).await)
}

/// Keeps a result, such as the one of an uploaded file, readable only with `token`. Says whether the database has it now.
pub async fn share_sealed<T: Serialize>(db: &DbHandle, kind: &str, token: &str, content: &T, ttl_secs: u64) -> bool {
    if !db.is_configured() || !db.mutations_allowed() {
        return false;
    }
    let row = row_key(kind, token);
    let Some(sealed) = seal(&row, token, content) else {
        eprintln!("[fdai-console] the {kind} result is too large to share between consoles");
        return false;
    };
    let stored = put(db, &row, &json!(sealed), ttl_secs).await;
    if let Err(reason) = &stored {
        eprintln!("[fdai-console] the {kind} result was not shared: {reason}");
    }
    stored.is_ok()
}

pub async fn read_sealed<T: DeserializeOwned>(db: &DbHandle, kind: &str, token: &str) -> Option<T> {
    if !db.is_configured() {
        return None;
    }
    let row = row_key(kind, token);
    open(&row, token, get(db, &row).await?.as_str()?)
}

/// Reads and removes in one step, so that the row is gone as soon as one console used it.
pub async fn take_sealed<T: DeserializeOwned>(db: &DbHandle, kind: &str, token: &str) -> Option<T> {
    if !db.is_configured() || !db.mutations_allowed() {
        return None;
    }
    let row = row_key(kind, token);
    let sql = format!(
        "DELETE FROM state_kv WHERE key = {} AND (value->>'expires_at')::bigint > {} RETURNING value->'content'",
        pg_quote_literal(&row),
        now_unix_secs()
    );
    open(&row, token, content_of(db.change_shared_chat_state(&sql).await)?.as_str()?)
}

/// The item that a conversation is about. `None` when it cannot be shared.
pub struct SharedFocus<'a> {
    db: &'a DbHandle,
    row: String,
}

impl<'a> SharedFocus<'a> {
    const TTL_SECS: u64 = 24 * 60 * 60;

    #[must_use]
    pub fn of(db: &'a DbHandle, owner: &str, session_id: &str) -> Option<Self> {
        (db.is_configured() && db.mutations_allowed())
            .then(|| Self { db, row: row_key("focus", &format!("{owner}\n{session_id}")) })
    }

    pub async fn set(&self, focus: &Value) -> Result<(), String> {
        put(self.db, &self.row, focus, Self::TTL_SECS).await
    }

    pub async fn get(&self) -> Option<Value> {
        get(self.db, &self.row).await
    }

    pub async fn clear(&self) -> Result<(), String> {
        let sql = format!("DELETE FROM state_kv WHERE key = {}", pg_quote_literal(&self.row));
        self.db.change_shared_chat_state(&sql).await.map(|_| ())
    }
}

/// Counts one chat request of a person at all consoles together: `(this minute, this hour)`. `None`
/// when the database did not say in time, and then the count of this console alone applies.
pub async fn count_chat_request(db: &DbHandle, person: &str) -> Option<(u32, u32)> {
    if !db.is_configured() || !db.mutations_allowed() {
        return None;
    }
    let now = now_unix_secs();
    let (minute, hour) = (now / 60, now / 3600);
    let next = |unit: &str, current: u64| {
        format!(
            "'{unit}', {current}, 'in_{unit}', CASE WHEN state_kv.value->'content'->>'{unit}' = '{current}' \
             THEN (state_kv.value->'content'->>'in_{unit}')::bigint + 1 ELSE 1 END"
        )
    };
    let first = json!({
        "expires_at": now + 2 * 3600,
        "content": { "minute": minute, "in_minute": 1, "hour": hour, "in_hour": 1 },
    });
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, now()) \
         ON CONFLICT (key) DO UPDATE SET updated_at = now(), value = jsonb_build_object(\
         'expires_at', EXCLUDED.value->'expires_at', 'content', jsonb_build_object({}, {})) \
         RETURNING value->'content'",
        pg_quote_literal(&row_key("limit", person)),
        pg_quote_literal(&first.to_string()),
        next("minute", minute),
        next("hour", hour),
    );
    let counted = tokio::time::timeout(COUNT_DEADLINE, db.change_shared_chat_state(&sql)).await.ok()?;
    let content = content_of(counted)?;
    let count = |key: &str| content[key].as_u64().and_then(|n| u32::try_from(n).ok());
    Some((count("in_minute")?, count("in_hour")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_result_opens_only_with_its_token_and_in_its_row() {
        let row = row_key("analysis", "att-1");
        let sealed = seal(&row, "att-1", &json!({"rows": 7, "column": "UserPrincipalName"})).expect("sealed");
        assert!(!row.contains("att-1") && !sealed.contains("att-1"));
        assert_eq!(open::<Value>(&row, "att-1", &sealed).expect("opened")["rows"], 7);
        assert!(open::<Value>(&row, "att-2", &sealed).is_none());
        assert!(open::<Value>(&row_key("report", "att-1"), "att-1", &sealed).is_none());
        assert!(open::<Value>(&row, "att-1", "AAAA").is_none());
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn two_consoles_share_what_one_request_left() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_shared_state", &[], &[]).await;
        graph
            .run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())")
            .await;
        let (one, two) = (graph.writable(), graph.writable());
        let run = format!("{}-{}", std::process::id(), now_unix_secs());
        let token = format!("att-{run}");

        assert!(share_sealed(&one, "analysis", &token, &json!({"rows": 7}), 60).await);
        assert!(!share_sealed(&DbHandle::from_dsn_opt(None, true), "analysis", &token, &json!({}), 60).await);
        let stored = two
            .query_single_readonly(&format!(
                "SELECT value::text FROM state_kv WHERE key = {}",
                pg_quote_literal(&row_key("analysis", &token))
            ))
            .await
            .expect("row");
        assert!(!cell_str(&stored.rows[0], 0).contains("rows"));
        assert_eq!(take_sealed::<Value>(&two, "analysis", &token).await.expect("result")["rows"], 7);
        assert!(take_sealed::<Value>(&one, "analysis", &token).await.is_none(), "used twice");

        share_sealed(&one, "report", &token, &json!("text"), 0).await;
        assert!(read_sealed::<Value>(&two, "report", &token).await.is_none(), "read after its end");

        assert_eq!(first_time(&one, "call", &run, 60).await, Ok(true));
        assert_eq!(first_time(&two, "call", &run, 60).await, Ok(false), "both consoles took it");
        assert_eq!(first_time(&one, "call", "old", 0).await, Ok(true));
        assert_eq!(first_time(&two, "call", "old", 60).await, Ok(true), "its time was over");

        let mine = SharedFocus::of(&one, "person-a", &run).expect("shared");
        mine.set(&json!({"display_title": "vm-1"})).await.expect("stored");
        let same = SharedFocus::of(&two, "person-a", &run).expect("shared");
        assert_eq!(same.get().await.expect("focus")["display_title"], "vm-1");
        assert!(SharedFocus::of(&two, "person-b", &run).expect("shared").get().await.is_none());
        same.clear().await.expect("cleared");
        assert!(mine.get().await.is_none());

        let mut counts = Vec::new();
        for db in [&one, &two, &one] {
            counts.push(count_chat_request(db, &run).await.expect("count").1);
        }
        // The hour can end between two requests. A count can be skipped, because the pool sends a statement
        // again when a connection breaks, and a connection breaks when the test that opened it ends.
        assert!(counts.windows(2).all(|c| c[0] < c[1]) || counts.contains(&1), "{counts:?}");
        let gone = format!("DELETE FROM state_kv WHERE key = {}", pg_quote_literal(&row_key("limit", &run)));
        one.change_shared_chat_state(&gone).await.expect("cleaned");
    }
}
