// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How the entries stand that a person posted to another service from the chat, such as a ticket in Jira.
//!
//! The state is read from the service when the person opens the list or asks for it, and never by itself. A
//! connected server is only asked through a tool for reading that an Owner picked. Nothing is changed there.

use super::outside_tools::{harmless, remember};
use super::planned_evidence::{asked_in_english, PlannedEvidence};
use super::planned_orders::PlannedOrder;
use super::*;
use crate::domains::settings::{connected_for_chat, ConnectedServer};
use crate::repos::chat::outside_entries::{self as records, OutsideEntry};
use crate::repos::chat::LookupResult;
use crate::repos::repository_documents::issues;
use fdai_http_runtime::mcp_client::{call_tools, Call, Problem, Reply};
use serde_json::Map;

pub(super) const SOURCE: &str = "posted_entries";
/// An entry that was looked up a moment ago is not asked for again.
const FRESH_SECONDS: i64 = 120;
/// A finished entry can be opened again, so it is looked up again after this time.
const DONE_SECONDS: i64 = 86_400;
const MOST_READ: usize = 20;
const MOST_SAID: usize = 10;

/* ---------- A new entry ---------- */

/// `OPS-12`, as Jira names a ticket.
fn is_jira_key(text: &str) -> bool {
    text.len() <= 40 && text.split_once('-').is_some_and(|(project, number)| {
        project.len() >= 2 && project.starts_with(|c: char| c.is_ascii_uppercase()) && project.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
    })
}

fn data_of(reply: &Reply) -> Value {
    if reply.data.is_null() { serde_json::from_str(reply.text.trim()).unwrap_or(Value::Null) } else { reply.data.clone() }
}

/// What the service calls the new entry, when its answer says so by itself.
pub(super) fn key_in(reply: &Reply) -> Option<String> {
    let data = data_of(reply);
    let inner = data.as_object().into_iter().flat_map(|all| all.values()).filter(|one| one.is_object());
    std::iter::once(&data).chain(inner).find_map(|one| one["key"].as_str().filter(|key| is_jira_key(key)).map(String::from).or_else(|| one["number"].as_u64().map(|n| n.to_string())))
}

/// The number or the key in the address of an entry.
fn key_of_link(link: &str) -> Option<String> {
    let path = link.split(['?', '#']).next().unwrap_or(link);
    let mut parts = path.rsplit('/');
    let (last, before) = (parts.next()?, parts.next()?);
    let numbered = ["issues", "work_items", "edit", "pull"].contains(&before) && !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit());
    (numbered || before == "browse" && is_jira_key(last)).then(|| last.to_string())
}

pub(super) fn new_entry((id, owner): (&str, &str), (connection, address, name, tool): (&str, &str, &str, &str), title: &str, sent: &Map<String, Value>, link: Option<String>, key: Option<String>) -> OutsideEntry {
    let text = |name: &str| sent.get(name).and_then(Value::as_str).filter(|one| one.chars().count() <= 100);
    let given = || text("issueIdOrKey").map(String::from).or_else(|| sent.get("issue_number").and_then(Value::as_u64).map(|n| n.to_string()));
    // A tool for an entry that exists already names it. Otherwise the answer does.
    let key = given().or(key).or_else(|| link.as_deref().and_then(key_of_link)).unwrap_or_default();
    let place: Map<String, Value> = ["cloudId", "owner", "repo"].iter().filter_map(|name| Some(((*name).to_string(), json!(text(name)?)))).collect();
    // Jira names a new ticket without its page, but the site and the key are the page.
    let site = text("cloudId").filter(|site| site.ends_with(".atlassian.net") && site.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'));
    let link = link.or_else(|| Some(format!("https://{}/browse/{key}", site.filter(|_| is_jira_key(&key))?)));
    let title = harmless(title).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    OutsideEntry {
        id: id.into(), owner: owner.into(), at: now_utc_iso(), connection: connection.into(), address: address.into(), name: name.into(), tool: tool.into(), title, link, key, place: place.into(), ..OutsideEntry::default()
    }
}

pub(super) async fn keep(state: &AppState, entry: &OutsideEntry) {
    if let Err(reason) = records::add(&state.db, entry).await {
        // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
        eprintln!("[fdai-console] a posted entry is missing in the list of its person: {}", reason.escape_debug());
    }
}

/* ---------- Reading the state ---------- */

/// The calls that could read this entry, the best first. None for a page or a chat message, which has no state.
fn reading_calls(entry: &OutsideEntry) -> Vec<(&'static str, Value)> {
    let (place, tool) = (&entry.place, entry.tool.to_lowercase());
    if tool.contains("jira") && !place["cloudId"].is_null() {
        return vec![("getJiraIssue", json!({ "cloudId": place["cloudId"], "issueIdOrKey": entry.key }))];
    }
    let number = entry.key.parse::<u64>();
    if let (Ok(number), false, false) = (number, place["owner"].is_null(), place["repo"].is_null()) {
        let with = |more: Value| {
            let mut all = json!({ "owner": place["owner"], "repo": place["repo"], "issue_number": number });
            all.as_object_mut().into_iter().for_each(|all| all.extend(more.as_object().cloned().unwrap_or_default()));
            all
        };
        return vec![("issue_read", with(json!({ "method": "get" }))), ("get_issue", with(json!({})))];
    }
    Vec::new()
}

/// Whether the service has a state for it at all.
fn has_state(entry: &OutsideEntry) -> bool {
    let tool = entry.tool.to_lowercase();
    !tool.contains("page") && ["issue", "ticket", "jira", "work"].iter().any(|word| tool.contains(word))
}

/// The state in what a tool brought back: Jira names it deep inside, with a category beside it.
fn state_in(data: &Value, depth: u8) -> Option<(String, bool)> {
    let status = &data["fields"]["status"];
    if let Some(name) = status["name"].as_str() {
        return Some((name.to_string(), status["statusCategory"]["key"] == "done"));
    }
    if let Some(found) = issues::state_of(data) {
        return Some((found.word, found.done));
    }
    if depth == 0 {
        return None;
    }
    let inner: Vec<&Value> = match data {
        Value::Object(all) => all.values().collect(),
        // Of several entries none is surely the one that was asked for.
        Value::Array(all) if all.len() == 1 => all.iter().collect(),
        _ => Vec::new(),
    };
    inner.into_iter().filter(|one| one.is_object() || one.is_array()).find_map(|one| state_in(one, depth - 1))
}

fn state_of_reply(reply: Result<Reply, Problem>) -> Result<(String, bool), String> {
    let reply = reply.map_err(|problem| problem.code)?;
    if reply.failed {
        return Err(String::from("entry_not_found"));
    }
    let (word, done) = state_in(&data_of(&reply), 4).ok_or("state_unclear")?;
    let word: String = harmless(&word).split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !"[]()`*<>|".contains(*c)).take(60).collect();
    if word.is_empty() { Err(String::from("state_unclear")) } else { Ok((word, done)) }
}

fn is_due(entry: &OutsideEntry, now: i64) -> bool {
    has_state(entry) && now - entry.checked_at >= if entry.done && entry.problem.is_empty() { DONE_SECONDS } else { FRESH_SECONDS }
}

/// Whether the entry was posted through this very connection. The place of a server is used again, and a new one
/// there must neither get the key of an old entry nor name its state.
fn is_from(entry: &OutsideEntry, connection: &str, address: &str) -> bool {
    !address.is_empty() && entry.connection == connection && entry.address == address
}

fn server_of<'a>(servers: &'a [ConnectedServer], slot: &str, address: &str) -> Option<&'a ConnectedServer> {
    servers.iter().find(|one| !address.is_empty() && one.slot.to_string() == slot && one.endpoint.address() == address)
}

/// Looks up how the entries stand now and keeps the answer. One that could not be read keeps its last state,
/// and says why.
async fn read_states(state: &AppState, person: &str, entries: &mut [OutsideEntry], all: bool) {
    let now = i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0);
    let due: Vec<usize> = (0..entries.len()).filter(|i| if all { has_state(&entries[*i]) } else { is_due(&entries[*i], now) }).take(MOST_READ).collect();
    if due.is_empty() {
        return;
    }
    let (servers, places) = tokio::join!(connected_for_chat(state), issues::targets(&state.db));
    let servers = servers.map(|found| found.ready).unwrap_or_default();
    let mut found: Vec<(usize, Result<(String, bool), String>)> = Vec::new();
    let (of_servers, of_places): (Vec<usize>, Vec<usize>) = due.into_iter().partition(|i| entries[*i].connection.parse::<u8>().is_ok());
    found.extend(futures_util::future::join_all(of_places.into_iter().map(|i| {
        let (entry, place) = (&entries[i], places.iter().find(|place| is_from(&entries[i], &place.id, &place.address())));
        async move {
            let Some(place) = place else { return (i, Err(String::from("not_connected"))) };
            (i, place.state(&entry.key).await.map(|found| (found.word, found.done)).map_err(String::from))
        }
    })).await);
    let mut of_servers = of_servers;
    while let Some(first) = of_servers.first() {
        let (slot, address) = (entries[*first].connection.clone(), entries[*first].address.clone());
        let (mine, rest) = of_servers.into_iter().partition(|i| entries[*i].connection == slot && entries[*i].address == address);
        of_servers = rest;
        let server = server_of(&servers, &slot, &address);
        found.extend(of_server(state, person, server, entries, mine).await);
    }
    for (i, outcome) in found {
        let entry = &mut entries[i];
        entry.checked_at = now;
        match outcome {
            Ok((word, done)) => (entry.state, entry.done, entry.problem) = (word, done, String::new()),
            Err(code) => entry.problem = code,
        }
        if state.db.mutations_allowed() {
            if let Err(reason) = records::save(&state.db, entry).await {
                // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
                eprintln!("[fdai-console] the state of a posted entry was not kept: {}", reason.escape_debug());
            }
        }
    }
}

/// The entries of one connected server, in one exchange with it.
async fn of_server(state: &AppState, person: &str, server: Option<&ConnectedServer>, entries: &[OutsideEntry], mine: Vec<usize>) -> Vec<(usize, Result<(String, bool), String>)> {
    let Some(server) = server else { return mine.into_iter().map(|i| (i, Err(String::from("not_connected")))).collect() };
    let (mut out, mut calls, mut asked) = (Vec::new(), Vec::new(), Vec::new());
    for i in mine {
        let ways = reading_calls(&entries[i]);
        let picked = ways.iter().find_map(|(tool, arguments)| Some((tool, arguments, &server.picked.iter().find(|(name, _)| name == tool)?.1)));
        match picked {
            _ if entries[i].key.is_empty() => out.push((i, Err(String::from("entry_key_unknown")))),
            Some((tool, arguments, hash)) => {
                calls.push(Call { tool: (*tool).to_string(), hash: hash.clone(), arguments: arguments.as_object().cloned().unwrap_or_default(), write: false });
                asked.push(i);
            }
            None => out.push((i, Err(String::from(if ways.is_empty() { "state_not_offered" } else { "reading_not_picked" })))),
        }
    }
    if calls.is_empty() {
        return out;
    }
    // What leaves for another server is recorded before it leaves, here as in the chat.
    let sent: Vec<Value> = calls.iter().map(|call| json!({ "tool": call.tool, "sent": call.arguments })).collect();
    let record = json!({ "asked_by": person, "at": now_utc_iso(), "connection": server.slot, "name": server.name, "address": server.endpoint.address(), "calls": sent }).to_string();
    let recorded = state.db.execute_audited_kv_mutation(&format!("chat:outside-state:{}", server.slot), &record, if person.is_empty() { "local-console" } else { person }, "chat_outside_state_read", &crate::repos::operations::investigations::new_id()).await;
    if recorded.is_err() {
        out.extend(asked.into_iter().map(|i| (i, Err(String::from("not_recorded")))));
        return out;
    }
    match call_tools(&server.endpoint, server.token.as_deref(), &calls).await {
        Ok((listing, replies)) => {
            remember(state, server, &listing).await;
            out.extend(asked.into_iter().zip(replies.into_iter().map(state_of_reply)));
        }
        Err(problem) => out.extend(asked.into_iter().map(|i| (i, Err(problem.code.clone())))),
    }
    out
}

/* ---------- The list ---------- */

/// The state in words. What a team named itself stays as it is.
fn words_of(entry: &OutsideEntry) -> (String, String) {
    let (ko, en) = match entry.state.to_lowercase().as_str() {
        "open" | "opened" => ("열림", "Open"),
        "closed" => ("닫힘", "Closed"),
        "not planned" => ("하지 않기로 함", "Closed as not planned"),
        _ => return (entry.state.clone(), entry.state.clone()),
    };
    (ko.into(), en.into())
}

fn row(entry: &OutsideEntry) -> Value {
    let (ko, en) = words_of(entry);
    json!({
        "id": entry.id, "at": entry.at, "name": entry.name, "title": entry.title, "link": entry.link, "key": entry.key, "has_state": has_state(entry),
        "state_ko": ko, "state_en": en, "done": entry.done, "checked_ms": entry.checked_at * 1000, "problem": entry.problem, "connection": entry.connection,
    })
}

fn listed(entries: &[OutsideEntry]) -> Response {
    secure_json_response(StatusCode::OK, json!({ "items": entries.iter().map(row).collect::<Vec<_>>(), "most": records::MOST }))
}

fn refusal(status: StatusCode, code: &str) -> Response {
    secure_json_response(status, json!({ "error": code }))
}

/// The entries of the person with the state that was read last.
pub(super) async fn api_entries(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
    match records::of_person(&state.db, viewer.owner_id()).await {
        Ok(entries) => listed(&entries),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "entries_not_readable"),
    }
}

/// Looks up the state of each entry now. `{"all": true}` also asks for the ones that were read a moment ago.
pub(super) async fn api_entries_read(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return refusal(StatusCode::FORBIDDEN, code);
    }
    let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
    let Some(_write_lease) = try_acquire_chat_write_lease() else { return refusal(StatusCode::TOO_MANY_REQUESTS, "busy") };
    let Ok(mut entries) = records::of_person(&state.db, viewer.owner_id()).await else { return refusal(StatusCode::SERVICE_UNAVAILABLE, "entries_not_readable") };
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    read_states(&state, viewer.owner_id(), &mut entries, body["all"] == true).await;
    listed(&entries)
}

/* ---------- The question ---------- */

/// Whether a question asks how the person's own posted entries stand, such as "지난번에 만든 티켓 상태 알려줘".
fn asks_for_states(question: &str) -> bool {
    const THINGS: [&str; 8] = ["티켓", "이슈", "작업 항목", "올린 글", "ticket", "issue", "work item", "entries i posted"];
    const MADE: [&str; 12] = ["만든", "만들었던", "올린", "올렸던", "등록한", "등록했던", "created", "posted", "filed", "opened", "raised", "made"];
    const OWN: [&str; 14] = ["지난번", "지난 번", "내가", "제가", "방금", "아까", "우리가", "여기서", "채팅에서", " i ", " we ", "my ", "last ", "earlier"];
    const STATE: [&str; 16] = ["상태", "어떻게 됐", "어떻게 되", "처리됐", "처리되", "닫혔", "끝났", "진행", "status", "state", "closed", "done", "progress", "resolved", "finished", "happened"];
    let text = format!(" {} ", question.to_lowercase());
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    question.chars().count() <= 200 && has(&THINGS) && has(&MADE) && has(&OWN) && has(&STATE)
}

/// Why there is no state, in a few words.
fn why_not(code: &str) -> (&'static str, &'static str) {
    match code {
        "reading_not_picked" => ("읽기 도구가 꺼져 있어 확인하지 못함", "not read, because the tool for reading is off"),
        "not_connected" => ("연결이 꺼져 있어 확인하지 못함", "not read, because the connection is off"),
        "entry_not_found" => ("그 서비스에서 찾지 못함", "not found there"),
        "entry_key_unknown" => ("번호를 몰라 확인하지 못함", "not read, because its number is not known"),
        "token_needed" | "token_rejected" | "repository_token_missing" | "repository_no_access" | "not_allowed" => ("토큰이나 권한이 없어 확인하지 못함", "not read, because the token or the right is missing"),
        _ => ("확인하지 못함", "not read"),
    }
}

fn said_of(entry: &OutsideEntry, english: bool) -> String {
    let title: String = [entry.key.as_str(), entry.title.as_str()].iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" ").chars().filter(|c| !"[]()`*<>|".contains(*c)).collect();
    let name = entry.link.as_ref().map_or_else(|| title.clone(), |link| format!("[{title}]({link})"));
    let (ko, en) = words_of(entry);
    let state = if english { en } else { ko };
    let (not_ko, not_en) = why_not(&entry.problem);
    let state = match (entry.problem.is_empty(), state.is_empty()) {
        (true, false) => format!("**{state}**"),
        (true, true) => String::from(if english { "no state there" } else { "상태가 없는 글" }),
        (false, true) => String::from(if english { not_en } else { not_ko }),
        (false, false) => if english { format!("{state} at the last look, now {not_en}") } else { format!("마지막에 본 상태 {state}, 지금은 {not_ko}") },
    };
    format!("- {name}: {state} ({}, {})", entry.name, super::answer_delivery::minute(&entry.at))
}

/// How the entries of the person stand now. Without a posted entry the question goes its usual way.
pub(super) async fn asked(state: &AppState, req: &ParsedStreamRequest) -> Option<PlannedEvidence> {
    if !req.asked_agents.is_empty() || !asks_for_states(&req.raw_prompt) {
        return None;
    }
    let mut entries = records::of_person(&state.db, req.viewer.owner_id()).await.ok()?;
    entries.retain(has_state);
    if entries.is_empty() {
        return None;
    }
    let total = entries.len();
    entries.truncate(MOST_SAID);
    let started = Instant::now();
    read_states(state, req.viewer.owner_id(), &mut entries, false).await;
    Some(answered(&entries, total, asked_in_english(req), u64::try_from(started.elapsed().as_millis()).unwrap_or(0)))
}

fn answered(entries: &[OutsideEntry], total: usize, english: bool, read_ms: u64) -> PlannedEvidence {
    let open = entries.iter().filter(|one| !one.done && !one.state.is_empty() && one.problem.is_empty()).count();
    let done = entries.iter().filter(|one| one.done && one.problem.is_empty()).count();
    let text = |english: bool| {
        let lines = entries.iter().map(|one| said_of(one, english)).collect::<Vec<_>>().join("\n");
        let unread = entries.len() - open - done;
        let left = total - entries.len();
        let more = if left == 0 { String::new() } else if english { format!("\n\n{left} older ones are in the list of posted entries.") } else { format!("\n\n더 오래된 {left}건은 올린 글 목록에 있습니다.") };
        let unread = if unread == 0 { String::new() } else if english { format!(", {unread} could not be read") } else { format!(", 확인하지 못한 것이 {unread}건") };
        if english {
            format!("Of the last {} entries you posted from here, {open} are open and {done} are finished{unread}.\n\n{lines}{more}", entries.len())
        } else {
            format!("여기서 올린 최근 글 {}건 가운데 끝나지 않은 것이 {open}건, 끝난 것이 {done}건{unread}입니다.\n\n{lines}{more}", entries.len())
        }
    };
    let mut planned = PlannedEvidence::unread();
    planned.plan.intent = String::from("posted_entries");
    planned.plan.reading = String::from(if english { "State of the entries you posted" } else { "올린 글의 상태" });
    planned.read_ms = read_ms;
    planned.order = PlannedOrder { form: None, statement_ko: text(false), statement_en: text(true) };
    planned.results.push(LookupResult {
        source: String::from(SOURCE),
        what: planned.plan.reading.clone(),
        total: i64::try_from(total).ok(),
        listed: entries.len(),
        lines: entries.iter().map(|one| format!("{} {} {}", one.key, one.state, one.link.as_deref().unwrap_or(""))).collect(),
        observed_at: now_utc_iso(),
        ..LookupResult::default()
    });
    planned
}

#[cfg(test)]
#[path = "outside_entries_tests.rs"]
mod tests;
