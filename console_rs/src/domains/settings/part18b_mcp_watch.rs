// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps an eye on the outside tools. A token that expired or a tool that its server changed would only be
//! noticed when somebody asks the chat, so each connection that is on is checked every half hour. What is
//! wrong is a line behind the bell of an Owner, and it leaves by itself when the connection works again.

use super::*;
use crate::repos::operations::{connection_row, InboxRow};
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_secs(300);
/// Without a few seconds less, every seventh look would do the work of the sixth.
const CHECK_EVERY_MS: u64 = 30 * 60_000 - 15_000;
const SCREEN: &str = "/settings/integrations?tab=tools";

/// A check that failed is repeated at the next look, until it is sure enough to tell somebody.
fn is_due(seen: Option<&Seen>, now: u64) -> bool {
    let Some(seen) = seen else { return true };
    (seen.problem.is_some() && seen.failures < FAILURES_TO_TELL) || now.saturating_sub(seen.at_ms) >= CHECK_EVERY_MS
}

async fn check(state: &AppState, slot: u8) -> Result<(), Box<Response>> {
    let Some(tested) = connection(state, slot).await?.filter(|c| c.on) else { return Ok(()) };
    let Ok(endpoint) = Endpoint::parse(&tested.address, local_server_allowed()) else { return Ok(()) };
    if !is_due(seen(state, slot).await?.filter(|s| s.address == tested.address).as_ref(), now_ms()) {
        return Ok(());
    }
    let outcome = mcp_client::list_tools(&endpoint, token_for(slot, &tested, &endpoint.origin()).as_deref()).await;

    let _turn = ONE_CHANGE.lock().await;
    // An Owner may have changed or removed it while the server was asked.
    let Some(now) = connection(state, slot).await?.filter(|c| c.on && c.address == tested.address) else { return Ok(()) };
    let next = seen_after(&tested.address, seen(state, slot).await?, outcome, now_ms(), &now);
    keep(state, slot, &next).await;
    Ok(())
}

/// A measurement and not a decision of a person, so it needs no line in the audit log.
async fn keep(state: &AppState, slot: u8, seen: &Seen) {
    let quoted = |text: &str| fdai_adapter_postgres::pg_quote_literal(text);
    let sql = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
        quoted(&format!("{SEEN_PREFIX}{slot}")),
        quoted(&json!(seen).to_string()),
    );
    if state.db.change_shared_job(&sql).await.is_err() {
        eprintln!("[fdai-console] the check of an outside tool was not saved");
    }
}

/// With several Consoles one of them checks.
pub fn spawn_outside_tool_watch(state: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !state.db.is_configured() || !state.db.settings_mutations_allowed() || !crate::shared_work::is_mine() {
                continue;
            }
            for slot in 1..=SLOTS {
                // An unreadable row is read again at the next look.
                let _ = check(&state, slot).await;
            }
        }
    });
}

fn words(connection: &Connection, seen: &Seen) -> Option<[(String, String); 2]> {
    let what = trouble(connection, seen)?;
    let name = &connection.name;
    if what != "no_connection" {
        let lost = lost_tools(connection, seen.listing.as_ref()?);
        let (few, more) = (lost.iter().take(3).copied().collect::<Vec<_>>().join(", "), lost.len().saturating_sub(3));
        let (ko, en) = if more > 0 { (format!("{few} 외 {more}개"), format!("{few} and {more} more")) } else { (few.clone(), few) };
        return Some([
            (format!("외부 도구 확인 필요: {name}"), format!("Outside tools to check: {name}")),
            (format!("서버가 바꾸거나 없앤 도구는 채팅이 쓰지 않습니다: {ko}"), format!("The chat does not use the tools that the server changed or dropped: {en}")),
        ]);
    }
    let code = seen.problem.as_ref().map_or("", |p| p.code.as_str());
    let (ko, en) = match code {
        "token_needed" | "token_rejected" => ("서버가 토큰을 받아들이지 않습니다. 새 토큰을 넣으세요.", "The server does not accept the token. Enter a new one."),
        "not_allowed" | "server_refused" => ("서버가 요청을 거절했습니다. 토큰의 권한을 확인하세요.", "The server refused the request. Check the permissions of the token."),
        "name_not_found" | "no_answer" | "refused" | "cut_off" | "foreign_certificate" => ("서버까지 연결되지 않습니다. 주소와 방화벽을 확인하세요.", "The server cannot be reached. Check the address and the firewall."),
        _ => ("서버가 도구 목록을 주지 않습니다. 화면에서 원인을 확인하세요.", "The server does not give its list of tools. See the cause on the screen."),
    };
    Some([(format!("외부 도구 연결 끊김: {name}"), format!("Outside tool server lost: {name}")), (ko.into(), en.into())])
}

/// The lines behind the bell of an Owner, who is the only one that can change a connection.
pub(crate) async fn outside_tool_rows(state: &AppState, headers: &HeaderMap) -> Vec<InboxRow> {
    if !state.db.settings_mutations_allowed() || verify_mutation_actor(headers, true, RECORDED_OWNER).await.is_err() {
        return Vec::new();
    }
    let sql = format!("SELECT key, value::text FROM state_kv WHERE key LIKE '{KEY_PREFIX}%' OR key LIKE '{SEEN_PREFIX}%' LIMIT {}", 2 * u32::from(SLOTS));
    let Ok(table) = state.db.query_single_readonly(&sql).await else { return Vec::new() };
    let kept: std::collections::HashMap<String, String> = table.rows.iter().map(|row| (crate::db::cell_str(row, 0), crate::db::cell_str(row, 1))).collect();
    let mut rows = Vec::new();
    for slot in 1..=SLOTS {
        let connection = kept.get(&format!("{KEY_PREFIX}{slot}")).and_then(|v| serde_json::from_str::<Connection>(v).ok());
        let seen = kept.get(&format!("{SEEN_PREFIX}{slot}")).and_then(|v| serde_json::from_str::<Seen>(v).ok());
        let (Some(connection), Some(seen)) = (connection, seen) else { continue };
        if let Some([title, body]) = words(&connection, &seen) {
            let since_ms = seen.trouble.as_ref().map_or(seen.at_ms, |t| t.since_ms);
            rows.push(connection_row(&format!("{slot} {}", connection.address), since_ms, title, body, SCREEN));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(hash: &str) -> Tool {
        Tool { name: "search".into(), title: String::new(), description: String::new(), read_only: true, destructive: false, unsaid: false, suspicious: false, hash: hash.into(), input: Value::Null }
    }

    fn listing(hash: &str) -> Listing {
        Listing { tools: vec![tool(hash)], ..Listing::default() }
    }

    fn connected() -> Connection {
        let picked = Picked { name: "search".into(), title: String::new(), hash: "a".into(), ask: false, write: false };
        Connection { name: "Docs".into(), address: "https://tools.example.com/mcp".into(), on: true, tools: vec![picked], ..Connection::default() }
    }

    fn failed(before: Option<Seen>, at_ms: u64, c: &Connection) -> Seen {
        seen_after(&c.address, before, Err(Problem::new("token_rejected")), at_ms, c)
    }

    #[test]
    fn an_owner_hears_of_a_lost_server_after_three_checks_and_once() {
        let c = connected();
        let good = seen_after(&c.address, None, Ok(listing("a")), 1, &c);
        assert!(words(&c, &good).is_none() && !is_due(Some(&good), 2));
        let first = failed(Some(good), 10, &c);
        assert!(words(&c, &first).is_none() && is_due(Some(&first), 11), "a restart of the server is no news");
        let third = failed(Some(failed(Some(first), 20, &c)), 30, &c);
        let [title, body] = words(&c, &third).unwrap();
        assert!(title.0.contains("Docs") && body.0.contains("토큰"), "{title:?} {body:?}");
        assert!(!is_due(Some(&third), 31), "from now on every half hour");
        let later = failed(Some(third.clone()), 9_000_000, &c);
        assert_eq!(later.trouble, third.trouble, "the time stays, so the line does not turn new again");
        let back = seen_after(&c.address, Some(later), Ok(listing("a")), 9_000_001, &c);
        assert!(words(&c, &back).is_none() && back.trouble.is_none() && back.failures == 0);
    }

    #[test]
    fn a_changed_tool_is_told_and_a_connection_that_is_off_is_not() {
        let mut c = connected();
        let changed = seen_after(&c.address, None, Ok(listing("b")), 5, &c);
        assert!(words(&c, &changed).unwrap()[1].1.contains("search"));
        c.tools[0].hash = "b".into();
        assert!(words(&c, &changed).is_none(), "picked again");
        c.tools[0].hash = "a".into();
        c.on = false;
        assert!(words(&c, &changed).is_none());
        c.on = true;
        c.address = "https://other.example.com/mcp".into();
        assert!(words(&c, &changed).is_none(), "another server");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_server_that_cannot_be_reached_is_kept_with_the_time_of_the_third_check() {
        let graph = crate::repos::test_graph::TestGraph::create("mcp_watch", &[], &[]).await;
        graph.run("CREATE TABLE IF NOT EXISTS state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())").await;
        let mut state = AppState::from_repo_root(std::path::PathBuf::from("."), "http://127.0.0.1:59996".to_string());
        state.db = graph.writable();
        let c = Connection { address: "https://tools.example.invalid/mcp".into(), ..connected() };
        graph.run(&format!("INSERT INTO state_kv (key, value) VALUES ('{KEY_PREFIX}1', '{}')", json!(c))).await;
        let mut kept = Vec::new();
        for _ in 0..4 {
            check(&state, 1).await.ok();
            kept.push(seen(&state, 1).await.ok().flatten().unwrap());
        }
        drop(state);
        graph.remove().await;
        assert_eq!(kept.iter().map(|s| (s.failures, s.trouble.is_some())).collect::<Vec<_>>(), [(1, false), (2, false), (3, true), (3, true)], "the fourth check is not due yet");
        assert!(words(&c, &kept[3]).is_some());
    }
}
