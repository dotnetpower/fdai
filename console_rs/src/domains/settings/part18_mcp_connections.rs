// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Outside tool servers (MCP): an Owner enters one, tests it and picks single tools of it.
//!
//! Every connection starts switched off. The settings only ask a server for its list of tools. The chat
//! calls the picked tools of the connections that are on (`chat/outside_tools.rs`). A picked tool keeps
//! the fingerprint of the texts that the Owner saw. When the server changes them, the tool stops counting
//! until an Owner picks it again.

#[path = "part18b_mcp_watch.rs"]
mod watch;
pub(crate) use watch::outside_tool_rows;
pub use watch::spawn_outside_tool_watch;

use super::part11_environment_settings::save_environment_setting;
use super::settings_json_response;
use crate::domains::governance::{normal_work_routes::RECORDED_OWNER, validate_same_origin_mutation};
use crate::mutation_auth::{verify_mutation_actor, MutationActor};
use crate::{repos, AppState};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_contracts::runtime_settings;
use fdai_http_runtime::mcp_client::{self, Endpoint, Listing, Problem, Tool};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

const BASE: &str = "/api/v1/settings/mcp-connections";
/// One row for each connection, so two changes of two connections cannot overwrite each other.
const KEY_PREFIX: &str = "settings:mcp-connection:v1:";
/// What the server answered last. A test never changes what an Owner decided.
const SEEN_PREFIX: &str = "settings:mcp-connection-seen:v1:";
/// Each connection has a secret setting of its own: `FDAI_MCP_TOKEN_1` and so on.
const SLOTS: u8 = 5;
const MAX_NAME_CHARS: usize = 40;
const HISTORY: usize = 20;
/// How many checks in a row have to fail before an Owner is told.
const FAILURES_TO_TELL: u32 = 3;
/// `on` also accepts `http://127.0.0.1`, for a test server on a developer's computer.
const LOCAL_SERVER_ENV: &str = "FDAI_MCP_LOCAL_TEST_SERVER";

static ONE_CHANGE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Connection {
    name: String,
    address: String,
    on: bool,
    /// The server that the token was entered for. It never goes to another one.
    token_origin: Option<String>,
    tools: Vec<Picked>,
    history: Vec<Change>,
    removed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Picked {
    name: String,
    title: String,
    hash: String,
    /// The person who asks the question has to agree to each call.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ask: bool,
    /// It can write. Then only a person sends each call, from a form, and no model ever does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    write: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Change {
    what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool: Option<String>,
    by: String,
    at_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    address: String,
    at_ms: u64,
    problem: Option<Problem>,
    /// The last good answer. A failed test keeps it.
    listing: Option<Listing>,
    /// Failed checks in a row.
    #[serde(skip_serializing_if = "is_zero")]
    failures: u32,
    /// What is wrong with a connection that is on, and since when. See [`trouble`].
    #[serde(skip_serializing_if = "Option::is_none")]
    trouble: Option<Trouble>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Trouble {
    what: String,
    since_ms: u64,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

type Code = &'static str;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route(BASE, get(api_list).post(api_save))
        .route(&format!("{BASE}/test"), post(api_test))
        .route(&format!("{BASE}/tool"), post(api_tool))
        .route(&format!("{BASE}/ask"), post(api_ask))
        .route(&format!("{BASE}/switch"), post(api_switch))
        .route(&format!("{BASE}/remove"), post(api_remove))
}

fn token_setting(slot: u8) -> String {
    format!("FDAI_MCP_TOKEN_{slot}")
}

/// The token of this connection, only when it was entered for the server that is asked now.
fn token_for(slot: u8, connection: &Connection, origin: &str) -> Option<String> {
    connection.token_origin.as_deref().filter(|of| *of == origin)?;
    let name = token_setting(slot);
    runtime_settings::saved_value(&name).or_else(|| runtime_settings::installed_value(&name))
}

fn local_server_allowed() -> bool {
    !runtime_settings::is_deployed_venue()
        && runtime_settings::installed_value(LOCAL_SERVER_ENV).is_some_and(|v| v.eq_ignore_ascii_case("on"))
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn refused(status: StatusCode, code: &str) -> Response {
    settings_json_response(status, json!({ "ok": false, "error": code, "error_code": code }))
}

/* ---------- Rules ---------- */

impl Connection {
    fn note(&mut self, what: &str, tool: Option<&str>, by: &str, at_ms: u64) {
        self.history.insert(0, Change { what: what.into(), tool: tool.map(Into::into), by: by.into(), at_ms });
        self.history.truncate(HISTORY);
    }
}

/// Why an Owner cannot pick a tool, or `None` when it can be picked.
fn hindrance(tool: &Tool) -> Option<Code> {
    if tool.suspicious {
        return Some("suspicious");
    }
    tool.destructive.then_some("destructive")
}

/// Whether a picked tool still is what the Owner saw: `ready`, `changed`, `gone` or a [`hindrance`].
fn picked_state(picked: &Picked, listing: &Listing) -> Code {
    match listing.tools.iter().find(|t| t.name == picked.name) {
        None => "gone",
        Some(tool) => hindrance(tool).unwrap_or(match (picked.write, tool.read_only) {
            // The Owner allowed it to read, so it does not write now.
            (false, false) => "not_read_only",
            _ if tool.hash == picked.hash => "ready",
            _ => "changed",
        }),
    }
}

/// The answers that belong to the address of today.
fn listing_of<'a>(connection: &Connection, seen: Option<&'a Seen>) -> Option<&'a Listing> {
    seen.filter(|s| s.address == connection.address)?.listing.as_ref()
}

fn ready_tools(connection: &Connection, seen: Option<&Seen>) -> usize {
    let Some(listing) = listing_of(connection, seen) else { return 0 };
    connection.tools.iter().filter(|p| picked_state(p, listing) == "ready").count()
}

/// Takes over the name and the address. Another address is another server: nothing that an Owner allowed
/// for the old one counts there. Says whether the saved token has to go.
fn take_address(connection: &mut Connection, name: &str, endpoint: &Endpoint) -> bool {
    connection.name = name.to_string();
    connection.removed = false;
    let address = endpoint.address();
    if connection.address != address {
        connection.address = address;
        connection.on = false;
        connection.tools.clear();
    }
    connection.token_origin.take_if(|of| *of != endpoint.origin()).is_some()
}

fn pick(connection: &mut Connection, listing: &Listing, name: &str, hash: &str) -> Result<(), Code> {
    let tool = listing.tools.iter().find(|t| t.name == name).ok_or("tool_unknown")?;
    if let Some(code) = hindrance(tool) {
        return Err(code);
    }
    // The Owner allows the texts on the screen. A newer test may have brought others.
    if tool.hash != hash {
        return Err("tool_changed");
    }
    // Picking a changed tool again keeps how careful the Owner was.
    let ask = connection.tools.iter().any(|p| p.name == name && p.ask);
    connection.tools.retain(|p| p.name != name);
    connection.tools.push(Picked { name: tool.name.clone(), title: tool.title.clone(), hash: tool.hash.clone(), ask, write: !tool.read_only });
    Ok(())
}

/// Whether a picked tool is used at once or only after the person agreed.
fn set_ask(connection: &mut Connection, name: &str, ask: bool) -> Result<(), Code> {
    connection.tools.iter_mut().find(|p| p.name == name && !p.write).ok_or("tool_unknown")?.ask = ask;
    Ok(())
}

fn unpick(connection: &mut Connection, name: &str) {
    connection.tools.retain(|p| p.name != name);
    if connection.tools.is_empty() {
        connection.on = false;
    }
}

fn switch(connection: &mut Connection, seen: Option<&Seen>, on: bool) -> Result<(), Code> {
    if on && ready_tools(connection, seen) == 0 {
        return Err("no_tool_picked");
    }
    connection.on = on;
    Ok(())
}

fn view(slot: u8, connection: &Connection, seen: Option<&Seen>, has_token: bool) -> Value {
    let seen = seen.filter(|s| s.address == connection.address);
    let listing = seen.and_then(|s| s.listing.as_ref());
    let mut tools: Vec<Value> = listing.map_or_else(Vec::new, |l| {
        l.tools
            .iter()
            .map(|t| {
                let picked = connection.tools.iter().find(|p| p.name == t.name);
                json!({
                    "name": t.name, "title": t.title, "description": t.description, "hash": t.hash,
                    "blocked": hindrance(t), "picked": picked.map(|p| picked_state(p, l)), "ask": picked.is_some_and(|p| p.ask), "write": !t.read_only, "unsaid": t.unsaid,
                })
            })
            .collect()
    });
    // A picked tool that the server no longer offers stays in sight until an Owner removes it.
    let offered = |p: &&Picked| listing.is_some_and(|l| l.tools.iter().any(|t| t.name == p.name));
    tools.extend(connection.tools.iter().filter(|p| !offered(p)).map(|gone| {
        json!({
            "name": gone.name, "title": gone.title, "description": "", "hash": gone.hash,
            "blocked": Value::Null, "picked": if listing.is_some() { "gone" } else { "untested" }, "ask": gone.ask, "write": gone.write,
        })
    }));
    json!({
        "id": slot,
        "name": connection.name,
        "address": connection.address,
        "on": connection.on,
        "has_token": has_token,
        "tools": tools,
        "ready_tools": ready_tools(connection, seen),
        "history": connection.history,
        "test": seen.map(|s| json!({
            "at_ms": s.at_ms,
            "problem": s.problem,
            "server_name": listing.map(|l| &l.server_name),
            "server_version": listing.map(|l| &l.server_version),
            "protocol": listing.map(|l| &l.protocol),
            "skipped": listing.map_or(0, |l| l.skipped),
        })),
    })
}

/// What keeps the chat from using a connection that is on: `no_connection`, or `tools` with the picked tools
/// that the server changed or dropped. One failed check says nothing, because a server may restart.
fn trouble(connection: &Connection, seen: &Seen) -> Option<String> {
    if !connection.on || connection.removed || seen.address != connection.address {
        return None;
    }
    if seen.problem.is_some() {
        return (seen.failures >= FAILURES_TO_TELL).then(|| "no_connection".into());
    }
    let lost: Vec<&str> = lost_tools(connection, seen.listing.as_ref()?);
    (!lost.is_empty()).then(|| format!("tools {}", lost.join(" ")))
}

fn lost_tools<'a>(connection: &'a Connection, listing: &Listing) -> Vec<&'a str> {
    connection.tools.iter().filter(|p| picked_state(p, listing) != "ready").map(|p| p.name.as_str()).collect()
}

/* ---------- Storage ---------- */

async fn read<T: serde::de::DeserializeOwned>(state: &AppState, key: &str) -> Result<Option<T>, Box<Response>> {
    let failed = || Box::new(refused(StatusCode::BAD_GATEWAY, "settings_read_failed"));
    match repos::settings::fetch_kv_exact(&state.db, key).await {
        Ok(Some((value, _))) => serde_json::from_value(value).map(Some).map_err(|_| failed()),
        Ok(None) => Ok(None),
        Err(_) => Err(failed()),
    }
}

async fn connection(state: &AppState, slot: u8) -> Result<Option<Connection>, Box<Response>> {
    Ok(read::<Connection>(state, &format!("{KEY_PREFIX}{slot}")).await?.filter(|c| !c.removed))
}

async fn seen(state: &AppState, slot: u8) -> Result<Option<Seen>, Box<Response>> {
    read(state, &format!("{SEEN_PREFIX}{slot}")).await
}

async fn write(state: &AppState, prefix: &str, slot: u8, value: &impl Serialize, by: &str, action: &str) -> Result<(), Box<Response>> {
    let failed = || Box::new(refused(StatusCode::SERVICE_UNAVAILABLE, "settings_write_failed"));
    let payload = serde_json::to_string(value).map_err(|_| failed())?;
    state
        .db
        .execute_audited_kv_mutation(&format!("{prefix}{slot}"), &payload, by, &format!("settings.mcp_connection.{action}"), &format!("{slot}-{}", now_ms()))
        .await
        .map(drop)
        .map_err(|_| failed())
}

/* ---------- Routes ---------- */

/// Only a signed-in Owner changes something here, and always from this Console.
async fn owner(state: &AppState, headers: &HeaderMap) -> Result<MutationActor, Box<Response>> {
    if validate_same_origin_mutation(headers).is_err() {
        return Err(Box::new(refused(StatusCode::FORBIDDEN, "cross_origin_forbidden")));
    }
    if !state.db.is_configured() || !state.db.settings_mutations_allowed() {
        return Err(Box::new(refused(StatusCode::SERVICE_UNAVAILABLE, "settings_writes_disabled")));
    }
    verify_mutation_actor(headers, true, RECORDED_OWNER).await.map_err(|(status, code)| Box::new(refused(status, code)))
}

fn person(actor: &MutationActor) -> &str {
    actor.name.as_deref().unwrap_or(&actor.id)
}

async fn all(state: &AppState) -> Result<Vec<Value>, Box<Response>> {
    let mut found = Vec::new();
    for slot in 1..=SLOTS {
        if let Some(c) = connection(state, slot).await? {
            found.push(shown(slot, &c, seen(state, slot).await?.as_ref()));
        }
    }
    Ok(found)
}

fn shown(slot: u8, connection: &Connection, seen: Option<&Seen>) -> Value {
    let origin = Endpoint::parse(&connection.address, true).map(|e| e.origin()).unwrap_or_default();
    view(slot, connection, seen, token_for(slot, connection, &origin).is_some())
}

async fn api_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !state.db.is_configured() {
        return refused(StatusCode::SERVICE_UNAVAILABLE, "settings_read_failed");
    }
    let may_change = state.db.settings_mutations_allowed() && verify_mutation_actor(&headers, true, RECORDED_OWNER).await.is_ok();
    match all(&state).await {
        Ok(connections) => settings_json_response(
            StatusCode::OK,
            json!({ "connections": connections, "may_change": may_change, "most": SLOTS, "secrets_exposed": false }),
        ),
        Err(response) => *response,
    }
}

fn answer(outcome: Result<Value, Box<Response>>) -> Response {
    match outcome {
        Ok(connection) => settings_json_response(StatusCode::OK, json!({ "ok": true, "connection": connection, "secrets_exposed": false })),
        Err(response) => *response,
    }
}

fn bad(code: Code) -> Box<Response> {
    Box::new(refused(StatusCode::BAD_REQUEST, code))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRequest {
    id: Option<u8>,
    name: String,
    address: String,
    token: Option<String>,
}

async fn api_save(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<SaveRequest>) -> Response {
    answer(save(&state, &headers, req).await)
}

async fn save(state: &AppState, headers: &HeaderMap, req: SaveRequest) -> Result<Value, Box<Response>> {
    let actor = owner(state, headers).await?;
    let name = req.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(bad("name_invalid"));
    }
    let endpoint = Endpoint::parse(&req.address, local_server_allowed()).map_err(bad)?;
    let token = req.token.as_deref().map(str::trim).filter(|t| !t.is_empty());
    if token.is_some_and(|t| !mcp_client::is_token(t)) {
        return Err(bad("token_invalid"));
    }

    let _turn = ONE_CHANGE.lock().await;
    let (slot, before) = match req.id {
        Some(slot) if (1..=SLOTS).contains(&slot) => (slot, connection(state, slot).await?.ok_or_else(|| bad("connection_unknown"))?),
        Some(_) => return Err(bad("connection_unknown")),
        None => (free_slot(state).await?, Connection::default()),
    };
    let mut next = before.clone();
    let token_goes = take_address(&mut next, &name, &endpoint);
    let secret = token_setting(slot);
    let idem = format!("mcp-{slot}-{}", now_ms());
    if let Some(token) = token {
        save_environment_setting(state, &secret, Some(token), &actor.id, &idem).await?;
        next.token_origin = Some(endpoint.origin());
    } else if token_goes || (req.id.is_none() && runtime_settings::saved_value(&secret).is_some()) {
        save_environment_setting(state, &secret, None, &actor.id, &idem).await?;
    }
    let what = if req.id.is_none() { "added" } else if before.address != next.address { "address" } else if token.is_some() { "token" } else { "name" };
    next.note(what, None, person(&actor), now_ms());
    write(state, KEY_PREFIX, slot, &next, &actor.id, "saved").await?;
    Ok(shown(slot, &next, seen(state, slot).await?.as_ref()))
}

async fn free_slot(state: &AppState) -> Result<u8, Box<Response>> {
    for slot in 1..=SLOTS {
        if connection(state, slot).await?.is_none() {
            return Ok(slot);
        }
    }
    Err(bad("too_many_connections"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OneRequest {
    id: u8,
}

async fn existing(state: &AppState, slot: u8) -> Result<Connection, Box<Response>> {
    if !(1..=SLOTS).contains(&slot) {
        return Err(bad("connection_unknown"));
    }
    connection(state, slot).await?.ok_or_else(|| bad("connection_unknown"))
}

async fn api_test(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<OneRequest>) -> Response {
    answer(test(&state, &headers, req.id).await)
}

async fn test(state: &AppState, headers: &HeaderMap, slot: u8) -> Result<Value, Box<Response>> {
    let actor = owner(state, headers).await?;
    let tested = existing(state, slot).await?;
    let endpoint = Endpoint::parse(&tested.address, local_server_allowed()).map_err(bad)?;
    let outcome = mcp_client::list_tools(&endpoint, token_for(slot, &tested, &endpoint.origin()).as_deref()).await;

    let _turn = ONE_CHANGE.lock().await;
    // The address may have changed while the server was asked.
    let now = existing(state, slot).await?;
    let before = seen(state, slot).await?;
    let next = seen_after(&tested.address, before, outcome, now_ms(), &now);
    write(state, SEEN_PREFIX, slot, &next, &actor.id, "tested").await?;
    Ok(shown(slot, &now, Some(&next)))
}

fn seen_after(address: &str, before: Option<Seen>, outcome: Result<Listing, Problem>, at_ms: u64, connection: &Connection) -> Seen {
    let before = before.filter(|b| b.address == address).unwrap_or_default();
    let (problem, listing, failures) = match outcome {
        Ok(listing) => (None, Some(listing), 0),
        Err(problem) => (Some(problem), before.listing, before.failures.saturating_add(1)),
    };
    let mut seen = Seen { address: address.to_string(), at_ms, problem, listing, failures, trouble: None };
    seen.trouble = trouble(connection, &seen).map(|what| {
        let since_ms = before.trouble.filter(|t| t.what == what).map_or(at_ms, |t| t.since_ms);
        Trouble { what, since_ms }
    });
    seen
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolRequest {
    id: u8,
    tool: String,
    #[serde(default)]
    hash: String,
    on: bool,
}

async fn api_tool(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<ToolRequest>) -> Response {
    let outcome = change(&state, &headers, req.id, if req.on { "tool_on" } else { "tool_off" }, Some(&req.tool), |c, seen| {
        if !req.on {
            unpick(c, &req.tool);
            return Ok(());
        }
        let listing = listing_of(c, seen).ok_or("not_tested")?.clone();
        pick(c, &listing, &req.tool, &req.hash)
    });
    answer(outcome.await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskRequest {
    id: u8,
    tool: String,
    ask: bool,
}

async fn api_ask(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<AskRequest>) -> Response {
    let action = if req.ask { "tool_ask" } else { "tool_at_once" };
    answer(change(&state, &headers, req.id, action, Some(&req.tool), |c, _| set_ask(c, &req.tool, req.ask)).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SwitchRequest {
    id: u8,
    on: bool,
}

async fn api_switch(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<SwitchRequest>) -> Response {
    let action = if req.on { "turned_on" } else { "turned_off" };
    answer(change(&state, &headers, req.id, action, None, |c, seen| switch(c, seen, req.on)).await)
}

async fn change(
    state: &AppState,
    headers: &HeaderMap,
    slot: u8,
    action: &str,
    tool: Option<&str>,
    apply: impl FnOnce(&mut Connection, Option<&Seen>) -> Result<(), Code>,
) -> Result<Value, Box<Response>> {
    let actor = owner(state, headers).await?;
    let _turn = ONE_CHANGE.lock().await;
    let mut next = existing(state, slot).await?;
    let seen = seen(state, slot).await?;
    apply(&mut next, seen.as_ref()).map_err(|code| Box::new(refused(StatusCode::CONFLICT, code)))?;
    next.note(action, tool, person(&actor), now_ms());
    write(state, KEY_PREFIX, slot, &next, &actor.id, action).await?;
    Ok(shown(slot, &next, seen.as_ref()))
}

/// Forgets the token first. If the rest fails, the connection is still in the list and can be removed again.
async fn api_remove(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<OneRequest>) -> Response {
    let outcome = async {
        let actor = owner(&state, &headers).await?;
        let _turn = ONE_CHANGE.lock().await;
        let old = existing(&state, req.id).await?;
        if old.token_origin.is_some() {
            save_environment_setting(&state, &token_setting(req.id), None, &actor.id, &format!("mcp-{}-{}", req.id, now_ms())).await?;
        }
        write(&state, SEEN_PREFIX, req.id, &Seen::default(), &actor.id, "test_removed").await?;
        write(&state, KEY_PREFIX, req.id, &Connection { removed: true, ..Connection::default() }, &actor.id, "removed").await?;
        Ok(Value::Null)
    };
    answer(outcome.await)
}

/* ---------- For the chat ---------- */

/// A connection that an Owner switched on, with the tools that the Owner picked.
#[derive(Clone)]
pub(crate) struct ConnectedServer {
    pub(crate) slot: u8,
    pub(crate) name: String,
    pub(crate) endpoint: Endpoint,
    pub(crate) token: Option<String>,
    /// Name and fingerprint of each picked tool that reads.
    pub(crate) picked: Vec<(String, String)>,
    /// The same of each picked tool that writes. The chat offers these only as a form.
    pub(crate) writes: Vec<(String, String)>,
    /// The picked tools that are only used after the person agreed.
    pub(crate) ask: Vec<String>,
}

/// The connections as the chat sees them.
#[derive(Default)]
pub(crate) struct ChatConnections {
    pub(crate) ready: Vec<ConnectedServer>,
    /// Names of saved connections that are off or have no picked tool.
    pub(crate) off: Vec<String>,
}

/// `None` when the settings could not be read.
pub(crate) async fn connected_for_chat(state: &AppState) -> Option<ChatConnections> {
    if !state.db.is_configured() {
        return None;
    }
    let sql = format!("SELECT key, value::text FROM state_kv WHERE key LIKE '{KEY_PREFIX}%' ORDER BY key LIMIT {SLOTS}");
    let table = state.db.query_single_readonly(&sql).await.ok()?;
    let mut found = ChatConnections::default();
    for row in &table.rows {
        let (key, value) = (crate::db::cell_str(row, 0), crate::db::cell_str(row, 1));
        match server_for_chat(&key, &value, local_server_allowed()) {
            Some(server) => found.ready.push(server),
            None => found.off.extend(name_when_off(&value)),
        }
    }
    Some(found)
}

fn name_when_off(value: &str) -> Option<String> {
    let connection: Connection = serde_json::from_str(value).ok()?;
    (!connection.removed && !connection.name.is_empty()).then_some(connection.name)
}

fn server_for_chat(key: &str, value: &str, allow_local: bool) -> Option<ConnectedServer> {
    let slot = key.strip_prefix(KEY_PREFIX)?.parse().ok()?;
    let connection: Connection = serde_json::from_str(value).ok()?;
    if !connection.on || connection.removed || connection.tools.is_empty() {
        return None;
    }
    let endpoint = Endpoint::parse(&connection.address, allow_local).ok()?;
    let token = token_for(slot, &connection, &endpoint.origin());
    let ask = connection.tools.iter().filter(|p| p.ask).map(|p| p.name.clone()).collect();
    let (writes, picked): (Vec<Picked>, Vec<Picked>) = connection.tools.into_iter().partition(|p| p.write);
    let named = |tools: Vec<Picked>| tools.into_iter().map(|p| (p.name, p.hash)).collect();
    Some(ConnectedServer { slot, name: connection.name, endpoint, token, picked: named(picked), writes: named(writes), ask })
}

/// Keeps a list that the chat read, when it is not the known one, so that the settings show a changed tool.
pub(crate) async fn keep_listing_for_chat(state: &AppState, server: &ConnectedServer, listing: &Listing) {
    let _turn = ONE_CHANGE.lock().await;
    let address = server.endpoint.address();
    let Some(now) = connection(state, server.slot).await.ok().flatten().filter(|c| c.address == address) else { return };
    let Ok(before) = seen(state, server.slot).await else { return };
    // What a tool takes is not stored, so the two are compared as they are stored.
    let same = before.as_ref().is_some_and(|b| b.address == address && b.problem.is_none() && b.listing.as_ref().is_some_and(|l| json!(l) == json!(listing)));
    if !same {
        let next = seen_after(&address, before, Ok(listing.clone()), now_ms(), &now);
        let _ = write(state, SEEN_PREFIX, server.slot, &next, "chat", "tested").await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, hash: &str, read_only: bool, suspicious: bool) -> Tool {
        Tool { name: name.into(), title: String::new(), description: String::new(), read_only, destructive: false, unsaid: false, suspicious, hash: hash.into(), input: Value::Null }
    }

    fn seen_with(address: &str, tools: Vec<Tool>) -> Seen {
        Seen { address: address.into(), listing: Some(Listing { tools, ..Listing::default() }), ..Seen::default() }
    }

    fn github() -> (Connection, Seen) {
        let endpoint = Endpoint::parse("https://tools.example.com/mcp", false).unwrap();
        let mut c = Connection::default();
        assert!(!take_address(&mut c, "Tools", &endpoint));
        c.token_origin = Some(endpoint.origin());
        let seen = seen_with(&c.address, vec![tool("search", "h1", true, false), tool("write", "h2", false, false), tool("odd", "h3", true, true)]);
        (c, seen)
    }

    #[test]
    fn a_connection_starts_off_and_needs_a_picked_tool() {
        let (mut c, seen) = github();
        let listing = seen.listing.clone().unwrap();
        assert!(!c.on && c.tools.is_empty(), "nothing is picked by itself");
        assert_eq!(switch(&mut c, Some(&seen), true), Err("no_tool_picked"));
        assert_eq!(pick(&mut c, &listing, "odd", "h3"), Err("suspicious"));
        assert_eq!(pick(&mut c, &listing, "search", "older"), Err("tool_changed"));
        assert_eq!(pick(&mut c, &listing, "other", "h1"), Err("tool_unknown"));
        assert_eq!(pick(&mut c, &listing, "search", "h1"), Ok(()));
        assert_eq!(switch(&mut c, Some(&seen), true), Ok(()));
        assert_eq!(set_ask(&mut c, "write", true), Err("tool_unknown"));
        assert_eq!(set_ask(&mut c, "search", true), Ok(()));
        assert_eq!(pick(&mut c, &listing, "search", "h1"), Ok(()));
        assert!(c.tools[0].ask, "picking again keeps the choice");
        let stored = serde_json::to_string(&c).unwrap();
        assert_eq!(server_for_chat(&format!("{KEY_PREFIX}1"), &stored, false).unwrap().ask, ["search"]);
        assert_eq!(view(1, &c, Some(&seen), true)["tools"][0]["ask"], true);
        unpick(&mut c, "search");
        assert!(!c.on, "without a tool it is off again");
    }

    #[test]
    fn a_tool_that_writes_is_kept_apart_from_the_ones_that_read() {
        let (mut c, seen) = github();
        let mut listing = seen.listing.clone().unwrap();
        assert_eq!(pick(&mut c, &listing, "write", "h2"), Ok(()));
        assert_eq!(pick(&mut c, &listing, "search", "h1"), Ok(()));
        assert_eq!(set_ask(&mut c, "write", false), Err("tool_unknown"), "a person always confirms it");
        switch(&mut c, Some(&seen), true).unwrap();
        let server = server_for_chat(&format!("{KEY_PREFIX}1"), &serde_json::to_string(&c).unwrap(), false).unwrap();
        assert_eq!(server.picked, [("search".to_string(), "h1".to_string())]);
        assert_eq!(server.writes, [("write".to_string(), "h2".to_string())]);
        assert_eq!(view(1, &c, Some(&seen), true)["tools"][1]["write"], true);

        listing.tools[1].destructive = true;
        assert_eq!(pick(&mut c, &listing, "write", "h2"), Err("destructive"));
        assert_eq!(picked_state(&c.tools[0], &listing), "destructive");
    }

    #[test]
    fn a_tool_that_the_server_changed_stops_counting() {
        let (mut c, seen) = github();
        pick(&mut c, seen.listing.as_ref().unwrap(), "search", "h1").unwrap();
        assert_eq!(ready_tools(&c, Some(&seen)), 1);
        for (now, state) in [
            (vec![tool("search", "h9", true, false)], "changed"),
            (vec![tool("search", "h1", false, false)], "not_read_only"),
            (vec![], "gone"),
        ] {
            let later = seen_with(&c.address, now);
            assert_eq!(ready_tools(&c, Some(&later)), 0, "{state}");
            let shown = view(1, &c, Some(&later), true);
            assert_eq!((shown["tools"].as_array().unwrap().len(), &shown["tools"][0]["picked"]), (1, &json!(state)));
        }
        // A failed test keeps the last list, so nothing is lost while the server is away.
        let failed = seen_after(&c.address, Some(seen), Err(Problem::new("no_answer")), 5, &c);
        assert_eq!((ready_tools(&c, Some(&failed)), failed.problem.unwrap().code.as_str()), (1, "no_answer"));
    }

    #[test]
    fn another_address_is_another_server() {
        let (mut c, seen) = github();
        pick(&mut c, seen.listing.as_ref().unwrap(), "search", "h1").unwrap();
        switch(&mut c, Some(&seen), true).unwrap();

        let renamed = Endpoint::parse("https://tools.example.com/mcp", false).unwrap();
        assert!(!take_address(&mut c, "New name", &renamed) && c.on && c.tools.len() == 1);

        let other_path = Endpoint::parse("https://tools.example.com/other", false).unwrap();
        assert!(!take_address(&mut c, "Tools", &other_path), "the same server keeps its token");
        assert!(!c.on && c.tools.is_empty() && ready_tools(&c, Some(&seen)) == 0);

        let elsewhere = Endpoint::parse("https://tools.example.net/mcp", false).unwrap();
        assert!(take_address(&mut c, "Tools", &elsewhere) && c.token_origin.is_none());
        assert_eq!(token_for(1, &c, &elsewhere.origin()), None);
    }

    #[test]
    fn every_connection_has_a_registered_secret() {
        for slot in 1..=SLOTS {
            let spec = runtime_settings::catalog().get(&token_setting(slot)).expect("registered");
            assert!(spec.is_secret());
        }
        assert!(runtime_settings::catalog().get(&token_setting(SLOTS + 1)).is_none());
    }

    #[test]
    fn the_answer_holds_no_token() {
        let (c, seen) = github();
        let shown = view(1, &c, Some(&seen), true);
        assert_eq!((&shown["has_token"], &shown["on"]), (&json!(true), &json!(false)));
        assert!(shown.get("token").is_none() && shown.get("token_origin").is_none());
    }

    #[test]
    fn the_chat_gets_only_what_an_owner_switched_on() {
        let (mut c, seen) = github();
        pick(&mut c, seen.listing.as_ref().unwrap(), "search", "h1").unwrap();
        let load = |c: &Connection, key: &str| server_for_chat(key, &json!(c).to_string(), false);
        assert!(load(&c, "settings:mcp-connection:v1:1").is_none(), "off");
        c.on = true;
        let server = load(&c, "settings:mcp-connection:v1:1").unwrap();
        assert_eq!((server.slot, server.picked), (1, vec![("search".to_string(), "h1".to_string())]));
        assert!(load(&c, "settings:other:1").is_none());
        c.removed = true;
        assert!(load(&c, "settings:mcp-connection:v1:1").is_none());
    }
}
