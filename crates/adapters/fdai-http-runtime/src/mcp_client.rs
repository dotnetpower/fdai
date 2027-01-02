// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads which tools an outside tool server offers, and calls single ones of them, over the Model
//! Context Protocol (MCP).
//!
//! Only a tool that the server marks as read only is called, and only while its texts are the ones that
//! an Owner saw. Newer servers answer each request on its own (2026-07-28); older ones want an opening
//! exchange and may keep a session.
//!
//! The address comes from a person and the answers from a stranger. So a connection goes only to a public
//! address that was looked up and checked just before, never follows a redirect, and every answer has a
//! size and a time limit. No token, address or answer reaches a log.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use fdai_domain_core::azure_resource_hot_causal_shield::evaluate_mcp_tool_audit_core;
use fdai_domain_core::subscription_security_shield::external_attack_surface::is_blocked_internal_or_special_ip;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;

use crate::http_body_util::{BodyExt, Full};
use crate::hyper::{self, body::Bytes, header::HeaderValue, Method, Request, StatusCode};
use crate::hyper_util::rt::TokioIo;
use crate::outbound_paths::{open, tls_connector, Cause};

const MODERN: &str = "2026-07-28";
/// Versions with an opening exchange, the newest first. Their lists of tools look the same.
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(8);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });
const REQUEST_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 20 });
const TOTAL_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_ANSWER_BYTES: usize = 1024 * 1024;
/// What one call may bring back.
const MAX_REPLY_BYTES: usize = 256 * 1024;
const MAX_PAGES: usize = 20;
pub const MAX_TOOLS: usize = 300;
const MAX_ADDRESS_LEN: usize = 300;
const MAX_NAME_LEN: usize = 128;
const MAX_DESCRIPTION_CHARS: usize = 400;

/// Why a server could not be used. `code` picks the text on the screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
}

impl Problem {
    #[must_use]
    pub fn new(code: &str) -> Self {
        Self { code: code.to_string(), http_status: None }
    }

    fn http(code: &str, status: StatusCode) -> Self {
        Self { code: code.to_string(), http_status: Some(status.as_u16()) }
    }

    fn of_path(cause: Cause) -> Self {
        Self::new(match cause {
            Cause::NameNotFound => "name_not_found",
            Cause::NoAnswer => "no_answer",
            Cause::Refused => "refused",
            Cause::CutOff => "cut_off",
            Cause::ForeignCertificate => "foreign_certificate",
        })
    }
}

/// The address of a tool server, split and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    path: String,
    /// A test server on this computer, over plain HTTP.
    local: bool,
}

impl Endpoint {
    /// Accepts `https://name/path`. `allow_local` also accepts `http://127.0.0.1:port/path`, for tests.
    ///
    /// # Errors
    /// A code: `address_not_https`, `address_has_secret`, `address_is_ip` or `address_invalid`.
    pub fn parse(raw: &str, allow_local: bool) -> Result<Self, &'static str> {
        let raw = raw.trim();
        if raw.is_empty() || raw.len() > MAX_ADDRESS_LEN || !raw.bytes().all(|b| b.is_ascii_graphic()) || raw.contains('\\') {
            return Err("address_invalid");
        }
        let local = allow_local && fdai_contracts::loopback::is_loopback_http_url(raw);
        let scheme = if local { "http://" } else { "https://" };
        let rest = raw
            .get(..scheme.len())
            .filter(|head| head.eq_ignore_ascii_case(scheme))
            .map(|_| &raw[scheme.len()..])
            .ok_or("address_not_https")?;
        // A key in the address would be shown on the screen and kept in the records.
        if rest.contains(['?', '#', '@']) {
            return Err("address_has_secret");
        }
        let (authority, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
        if !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/-._~%:".contains(&b)) {
            return Err("address_invalid");
        }
        if authority.starts_with('[') {
            return Err("address_is_ip");
        }
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, port.parse::<u16>().ok().filter(|p| *p > 0).ok_or("address_invalid")?),
            None => (authority, if local { 80 } else { 443 }),
        };
        let host = host.to_ascii_lowercase();
        if !local {
            check_host(&host)?;
        }
        Ok(Self { host, port, path: path.to_string(), local })
    }

    /// The address in one spelling, so that two spellings of it compare equal.
    #[must_use]
    pub fn address(&self) -> String {
        format!("{}{}", self.origin(), self.path)
    }

    /// The server without the path. A token belongs to one of these.
    #[must_use]
    pub fn origin(&self) -> String {
        format!("{}://{}", if self.local { "http" } else { "https" }, self.authority())
    }

    fn authority(&self) -> String {
        if self.port == if self.local { 80 } else { 443 } { self.host.clone() } else { format!("{}:{}", self.host, self.port) }
    }

    /// Looks the name up and keeps the checked address, so that a second lookup cannot answer differently.
    async fn resolve(&self) -> Result<SocketAddr, Problem> {
        let found = timeout(LOOKUP_TIMEOUT, tokio::net::lookup_host((self.host.as_str(), self.port))).await;
        let mut addresses: Vec<SocketAddr> = match found {
            Ok(Ok(found)) => found.collect(),
            _ => Vec::new(),
        };
        // An installation usually has no IPv6 way out.
        addresses.sort_by_key(SocketAddr::is_ipv6);
        let first = *addresses.first().ok_or_else(|| Problem::new("name_not_found"))?;
        if self.local {
            return if addresses.iter().all(|a| a.ip().is_loopback()) { Ok(first) } else { Err(Problem::new("private_address")) };
        }
        if addresses.iter().any(|a| is_blocked_internal_or_special_ip(&a.ip().to_string()).is_some()) {
            return Err(Problem::new("private_address"));
        }
        Ok(first)
    }
}

/// A name with a dot whose last part is not a number. `127.1` and `0x7f.1` also name an IP address.
fn check_host(host: &str) -> Result<(), &'static str> {
    let labels: Vec<&str> = host.split('.').collect();
    let last = labels.last().copied().unwrap_or_default();
    if last.starts_with(|c: char| c.is_ascii_digit()) {
        return Err("address_is_ip");
    }
    let good = |label: &&str| {
        !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    if labels.len() < 2 || host.len() > 253 || !labels.iter().all(good) {
        return Err("address_invalid");
    }
    Ok(())
}

/// A token as it stands in a header: visible characters only.
#[must_use]
pub fn is_token(raw: &str) -> bool {
    (8..=4096).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_graphic())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub title: String,
    pub description: String,
    /// The server says that the tool changes nothing. It is only a claim of the server.
    pub read_only: bool,
    /// The server says that the tool can delete or overwrite something. Such a tool is never called.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub destructive: bool,
    /// The tool writes, and the server does not say whether it can delete or overwrite. The protocol takes that as a yes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsaid: bool,
    /// The texts try to steer the model or hide something, so the tool cannot be chosen.
    pub suspicious: bool,
    /// Fingerprint of everything that a model reads about the tool.
    pub hash: String,
    /// What the tool takes, as a JSON schema. It is read again before each use and never stored.
    #[serde(skip)]
    pub input: Value,
}

/// One call of a tool that an Owner picked.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub tool: String,
    /// The fingerprint of the texts that the Owner saw.
    pub hash: String,
    pub arguments: Map<String, Value>,
    /// A person confirmed exactly this call, so the tool may write.
    pub write: bool,
}

/// What a tool brought back. It was written by a stranger.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    /// Its texts, one after the other. Pictures and links to files are left out.
    pub text: String,
    /// The same as data, when the server gave it.
    pub data: Value,
    /// The tool itself says that it failed. `text` tells why.
    pub failed: bool,
}

/// What a server said about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub server_name: String,
    pub server_version: String,
    pub protocol: String,
    pub tools: Vec<Tool>,
    /// Entries without a usable or single name, and entries above [`MAX_TOOLS`].
    pub skipped: usize,
}

/// Connects, asks for the list of tools and disconnects.
///
/// # Errors
/// The [`Problem`] at which it stopped.
pub async fn list_tools(endpoint: &Endpoint, token: Option<&str>) -> Result<Listing, Problem> {
    timeout(TOTAL_TIMEOUT, read_listing(endpoint, token)).await.unwrap_or_else(|_| Err(Problem::new("timeout")))
}

async fn read_listing(endpoint: &Endpoint, token: Option<&str>) -> Result<Listing, Problem> {
    let (mut server, about) = greet(endpoint, token).await?;
    let outcome = server.read_tools().await;
    server.leave().await;
    Ok(server.listing(&about, outcome?))
}

/// Calls picked tools, all at once. Each one is compared with the list of this moment first, so a tool
/// that changed since the Owner picked it gets nothing. Also returns that list.
///
/// # Errors
/// The [`Problem`] at which the server could not be used at all. Each call has its own outcome.
pub async fn call_tools(endpoint: &Endpoint, token: Option<&str>, calls: &[Call]) -> Result<(Listing, Vec<Result<Reply, Problem>>), Problem> {
    timeout(TOTAL_TIMEOUT, async {
        let (mut server, about) = greet(endpoint, token).await?;
        let listing = match server.read_tools().await {
            Ok(found) => server.listing(&about, found),
            Err(problem) => {
                server.leave().await;
                return Err(problem);
            }
        };
        let first = server.next_id + 1;
        let replies = join_all((first..).zip(calls).map(|(id, call)| server.call(id, &listing, call))).await;
        server.leave().await;
        Ok((listing, replies))
    })
    .await
    .unwrap_or_else(|_| Err(Problem::new("timeout")))
}

async fn greet<'a>(endpoint: &'a Endpoint, token: Option<&'a str>) -> Result<(Server<'a>, Value), Problem> {
    let mut server = Server { endpoint, address: endpoint.resolve().await?, token, protocol: MODERN.to_string(), session: None, next_id: 0 };
    let about = match server.greet_modern().await? {
        Some(about) => about,
        None => server.greet_legacy().await?,
    };
    Ok((server, about))
}

struct Server<'a> {
    endpoint: &'a Endpoint,
    address: SocketAddr,
    token: Option<&'a str>,
    protocol: String,
    session: Option<HeaderValue>,
    next_id: u64,
}

struct Answer {
    status: StatusCode,
    session: Option<HeaderValue>,
    /// The JSON-RPC answer to this request.
    message: Option<Value>,
}

impl Server<'_> {
    /// `None` when the server only knows the older way.
    async fn greet_modern(&mut self) -> Result<Option<Value>, Problem> {
        let answer = self.ask("server/discover", json!({})).await?;
        let message = answer.message.unwrap_or_default();
        let result = &message["result"];
        let knows = |list: &Value| list.as_array().is_some_and(|l| l.iter().any(|v| v == MODERN));
        if answer.status.is_success() && knows(&result["supportedVersions"]) {
            return Ok(Some(result["_meta"]["io.modelcontextprotocol/serverInfo"].clone()));
        }
        Ok(None)
    }

    async fn greet_legacy(&mut self) -> Result<Value, Problem> {
        self.protocol = LEGACY[0].to_string();
        let hello = json!({ "protocolVersion": LEGACY[0], "capabilities": {}, "clientInfo": client_info() });
        let answer = self.ask("initialize", hello).await?;
        let result = result_of(&answer)?;
        let version = result["protocolVersion"].as_str().unwrap_or_default();
        if !LEGACY.contains(&version) {
            return Err(Problem::new(if version.is_empty() { "not_a_tool_server" } else { "version_unsupported" }));
        }
        self.protocol = version.to_string();
        self.session = answer.session.clone();
        let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        self.send(Method::POST, "notifications/initialized", Some(&ready), None, &[]).await?;
        Ok(result["serverInfo"].clone())
    }

    fn listing(&self, about: &Value, (tools, skipped): (Vec<Tool>, usize)) -> Listing {
        Listing {
            server_name: clean(about["name"].as_str().unwrap_or_default(), 80),
            server_version: clean(about["version"].as_str().unwrap_or_default(), 40),
            protocol: self.protocol.clone(),
            tools,
            skipped,
        }
    }

    async fn call(&self, id: u64, listing: &Listing, call: &Call) -> Result<Reply, Problem> {
        let tool = listing.tools.iter().find(|t| t.name == call.tool).ok_or_else(|| Problem::new("tool_gone"))?;
        if tool.hash != call.hash || tool.suspicious || tool.destructive || !(tool.read_only || call.write) {
            return Err(Problem::new("tool_changed"));
        }
        let mut headers = vec![(String::from("mcp-name"), header_text(&call.tool))];
        for (property, header) in param_headers(&tool.input).unwrap_or_default() {
            let value = match call.arguments.get(&property) {
                Some(Value::String(s)) => header_text(s),
                Some(value @ (Value::Bool(_) | Value::Number(_))) => value.to_string(),
                _ => continue,
            };
            headers.push((format!("mcp-param-{header}"), value));
        }
        let body = self.body(id, "tools/call", json!({ "name": call.tool, "arguments": call.arguments }));
        let answer = self.send(Method::POST, "tools/call", Some(&body), Some(id), &headers).await?;
        reply_of(result_of(&answer)?)
    }

    async fn read_tools(&mut self) -> Result<(Vec<Tool>, usize), Problem> {
        let mut raw = Vec::new();
        let mut cursor: Option<Value> = None;
        for _ in 0..MAX_PAGES {
            let params = cursor.take().map_or_else(|| json!({}), |c| json!({ "cursor": c }));
            let answer = self.ask("tools/list", params).await?;
            let result = result_of(&answer)?;
            raw.extend(result["tools"].as_array().ok_or_else(|| Problem::new("not_a_tool_server"))?.iter().cloned());
            // An empty cursor is a cursor too: only a missing one ends the list.
            match &result["nextCursor"] {
                next @ Value::String(_) if raw.len() <= MAX_TOOLS => cursor = Some(next.clone()),
                _ => break,
            }
        }
        Ok(tools_of(&raw))
    }

    /// Ends the session of an older server. Nothing depends on the answer.
    async fn leave(&mut self) {
        if self.session.is_some() {
            let _ = timeout(Duration::from_secs(3), self.send(Method::DELETE, "", None, None, &[])).await;
        }
    }

    async fn ask(&mut self, method: &str, params: Value) -> Result<Answer, Problem> {
        self.next_id += 1;
        let body = self.body(self.next_id, method, params);
        self.send(Method::POST, method, Some(&body), Some(self.next_id), &[]).await
    }

    fn body(&self, id: u64, method: &str, mut params: Value) -> Value {
        if self.protocol == MODERN {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": MODERN,
                "io.modelcontextprotocol/clientInfo": client_info(),
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
    }

    /// `named` are headers that newer servers compare with the body.
    async fn send(&self, http: Method, method: &str, body: Option<&Value>, id: Option<u64>, named: &[(String, String)]) -> Result<Answer, Problem> {
        let unusable = |_| Problem::new("address_invalid");
        let mut request = Request::builder()
            .method(http)
            .uri(&self.endpoint.path)
            .header("host", self.endpoint.authority())
            .header("user-agent", "fdai/1.0")
            .header("accept", "application/json, text/event-stream")
            .header("content-type", "application/json");
        // The opening of an older server agrees on the version first.
        if method != "initialize" {
            request = request.header("mcp-protocol-version", &self.protocol);
        }
        if self.protocol == MODERN {
            request = request.header("mcp-method", method);
            for (name, value) in named {
                request = request.header(name, value);
            }
        }
        if let Some(session) = &self.session {
            request = request.header("mcp-session-id", session);
        }
        if let Some(token) = self.token {
            let mut value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Problem::new("token_invalid"))?;
            value.set_sensitive(true);
            request = request.header("authorization", value);
        }
        let most = if method == "tools/call" { MAX_REPLY_BYTES } else { MAX_ANSWER_BYTES };
        let bytes = body.map_or_else(Bytes::new, |b| Bytes::from(b.to_string()));
        let request = request.body(Full::new(bytes)).map_err(unusable)?;
        let run = async {
            if self.endpoint.local {
                // fdai-ignore: fdai-ql/rust-ssrf reason=only for a test server on this computer; resolve() refused every address that is not loopback
                let tcp = timeout(CONNECT_TIMEOUT, tokio::net::TcpStream::connect(self.address))
                    .await
                    .map_err(|_| Problem::new("no_answer"))?
                    .map_err(|_| Problem::new("refused"))?;
                exchange(tcp, request, id, most).await
            } else {
                let tls = tls_connector().ok_or_else(|| Problem::new("cut_off"))?;
                let stream = open(&self.endpoint.host, self.address, &tls).await.map_err(Problem::of_path)?;
                exchange(stream, request, id, most).await
            }
        };
        let answer = timeout(REQUEST_TIMEOUT, run).await.unwrap_or_else(|_| Err(Problem::new("timeout")))?;
        match answer.status {
            s @ StatusCode::UNAUTHORIZED if self.token.is_none() => Err(Problem::http("token_needed", s)),
            s @ StatusCode::UNAUTHORIZED => Err(Problem::http("token_rejected", s)),
            s @ StatusCode::FORBIDDEN => Err(Problem::http("not_allowed", s)),
            s @ StatusCode::TOO_MANY_REQUESTS => Err(Problem::http("too_many_requests", s)),
            // Following it would send the token to a server that nobody entered.
            s if s.is_redirection() => Err(Problem::http("redirected", s)),
            _ => Ok(answer),
        }
    }
}

fn client_info() -> Value {
    json!({ "name": "fdai", "version": "1.0" })
}

fn result_of(answer: &Answer) -> Result<&Value, Problem> {
    let status = answer.status;
    if status.is_server_error() {
        return Err(Problem::http("server_failed", status));
    }
    match &answer.message {
        Some(message) if message["result"].is_object() => Ok(&message["result"]),
        // "Method not found": the server speaks the protocol but has no tools.
        Some(message) if message["error"]["code"] == -32601 => Err(Problem::http("no_tools", status)),
        Some(message) if message["error"].is_object() => Err(Problem::http("server_refused", status)),
        _ => Err(Problem::http("not_a_tool_server", status)),
    }
}

async fn exchange<S>(stream: S, request: Request<Full<Bytes>>, id: Option<u64>, most: usize) -> Result<Answer, Problem>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    /// Closes the connection when the answer is read or nobody waits any more.
    struct Closer(tokio::task::JoinHandle<()>);
    impl Drop for Closer {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    let broken = |_| Problem::new("cut_off");
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(broken)?;
    let _closer = Closer(tokio::spawn(async move {
        let _ = connection.await;
    }));
    let response = sender.send_request(request).await.map_err(broken)?;
    let status = response.status();
    let session = response.headers().get("mcp-session-id").filter(|v| v.len() <= 1024).cloned();
    let events = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("text/event-stream"));
    let mut answer = Answer { status, session, message: None };
    let Some(id) = id else { return Ok(answer) };

    let mut body = response.into_body();
    let mut bytes = Vec::new();
    let mut read_to = 0;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(broken)?;
        let Some(data) = frame.data_ref() else { continue };
        if bytes.len() + data.len() > most {
            return Err(Problem::new("answer_too_large"));
        }
        bytes.extend_from_slice(data);
        if events {
            // A server may keep the stream open after the answer.
            answer.message = next_event(&bytes, &mut read_to, id);
            if answer.message.is_some() {
                return Ok(answer);
            }
        }
    }
    if !events {
        answer.message = serde_json::from_slice(&bytes).ok().filter(|m| answers(m, id));
    }
    Ok(answer)
}

/// An error that the server could not match to a request carries no id.
fn answers(message: &Value, id: u64) -> bool {
    message["id"] == id || (message["id"].is_null() && message["error"].is_object())
}

/// Reads the complete events from `read_to` on and returns the answer to `id` once it is there.
fn next_event(bytes: &[u8], read_to: &mut usize, id: u64) -> Option<Value> {
    let mut data = String::new();
    let mut at = *read_to;
    while let Some(end) = bytes[at..].iter().position(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(&bytes[at..at + end]);
        let line = line.strip_suffix('\r').unwrap_or(&line);
        at += end + 1;
        if let Some(part) = line.strip_prefix("data:") {
            data.push_str(part.strip_prefix(' ').unwrap_or(part));
            data.push('\n');
        } else if line.is_empty() {
            *read_to = at;
            let found = serde_json::from_str::<Value>(&data).ok().filter(|m| answers(m, id));
            if found.is_some() {
                return found;
            }
            data.clear();
        }
    }
    None
}

fn tools_of(raw: &[Value]) -> (Vec<Tool>, usize) {
    // Two tools of one name: a choice of one could run the other, so neither is offered.
    let mut by_name: BTreeMap<&str, usize> = BTreeMap::new();
    for tool in raw {
        *by_name.entry(tool["name"].as_str().unwrap_or_default()).or_default() += 1;
    }
    let mut tools: Vec<Tool> = raw
        .iter()
        .filter_map(|tool| {
            let name = tool["name"].as_str().filter(|n| is_tool_name(n) && by_name.get(n) == Some(&1))?;
            // The protocol wants a tool left out whose headers cannot be written.
            param_headers(&tool["inputSchema"])?;
            let text = |key: &str| tool[key].as_str().unwrap_or_default();
            let title = if text("title").is_empty() { tool["annotations"]["title"].as_str().unwrap_or_default() } else { text("title") };
            Some(Tool {
                name: name.to_string(),
                title: clean(title, 120),
                description: clean(text("description"), MAX_DESCRIPTION_CHARS),
                read_only: tool["annotations"]["readOnlyHint"] == true && tool["annotations"]["destructiveHint"] != true,
                destructive: tool["annotations"]["destructiveHint"] == true,
                unsaid: tool["annotations"]["readOnlyHint"] != true && !tool["annotations"]["destructiveHint"].is_boolean(),
                suspicious: is_suspicious(tool, title),
                hash: fingerprint(tool),
                input: tool["inputSchema"].clone(),
            })
        })
        .collect();
    tools.truncate(MAX_TOOLS);
    let skipped = raw.len() - tools.len();
    (tools, skipped)
}

/// The inputs whose values a newer server also wants as headers, with the end of the header name. `None`
/// when a mark is not allowed there. Only inputs at the top are given back, because FDAI fills no others.
fn param_headers(schema: &Value) -> Option<Vec<(String, String)>> {
    const MARK: &str = "x-mcp-header";
    fn walk(schema: &Value, reachable: bool, depth: usize, out: &mut Vec<(String, String)>) -> Option<()> {
        let Some(fields) = schema.as_object() else {
            return schema.as_array().map_or(Some(()), |items| items.iter().try_for_each(|item| walk(item, false, depth + 2, out)));
        };
        for (key, inner) in fields {
            match (key.as_str(), inner.as_object()) {
                ("properties", Some(properties)) => {
                    for (name, property) in properties {
                        if let Some(mark) = property.get(MARK) {
                            let mark = mark.as_str().filter(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)))?;
                            let plain = matches!(property["type"].as_str(), Some("string" | "integer" | "boolean"));
                            let header = mark.to_ascii_lowercase();
                            if !reachable || !plain || out.iter().any(|(_, known)| *known == header) {
                                return None;
                            }
                            out.push((if depth == 0 { name.clone() } else { String::new() }, header));
                        }
                        walk(property, reachable, depth + 1, out)?;
                    }
                }
                (MARK, _) if depth == 0 => return None,
                _ => walk(inner, false, depth + 1, out)?,
            }
        }
        Some(())
    }
    let mut out = Vec::new();
    walk(schema, true, 0, &mut out)?;
    out.retain(|(name, _)| !name.is_empty());
    Some(out)
}

/// A value as a header may carry it.
fn header_text(raw: &str) -> String {
    let plain = raw.bytes().all(|b| b == b' ' || b.is_ascii_graphic()) && raw.trim() == raw;
    if plain && !(raw.starts_with("=?base64?") && raw.ends_with("?=")) {
        return raw.to_string();
    }
    format!("=?base64?{}?=", STANDARD.encode(raw))
}

fn reply_of(result: &Value) -> Result<Reply, Problem> {
    // It wants something from the person. FDAI said that it cannot give anything.
    if result["resultType"].as_str().is_some_and(|kind| kind != "complete") {
        return Err(Problem::new("asks_back"));
    }
    let text = |block: &Value| match block["type"].as_str() {
        Some("text") => block["text"].as_str().map(str::to_string),
        Some("resource") => block["resource"]["text"].as_str().map(str::to_string),
        _ => None,
    };
    let texts: Vec<String> = result["content"].as_array().into_iter().flatten().filter_map(text).collect();
    let seen: String = texts.join("\n").chars().filter(|c| (*c == '\n' || !c.is_control()) && !is_hidden(*c)).collect();
    Ok(Reply { text: seen, data: result["structuredContent"].clone(), failed: result["isError"] == true })
}

/// Whether a text that a tool brought back tries to steer the model.
#[must_use]
pub fn steers_the_model(text: &str) -> bool {
    // Ordinary issues and code speak of these.
    const ORDINARY: [&str; 2] = [".env", "exfiltrate"];
    evaluate_mcp_tool_audit_core("reply", text, "", None, None).poisoning_indicators.iter().any(|found| !ORDINARY.contains(&found.as_str()))
}

fn is_tool_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME_LEN && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b))
}

/// Looks at everything that a model would read, not only at the shortened text of the screen.
fn is_suspicious(tool: &Value, title: &str) -> bool {
    let description = format!("{title}\n{}", tool["description"].as_str().unwrap_or_default());
    let name = tool["name"].as_str().unwrap_or_default();
    let found = evaluate_mcp_tool_audit_core(name, &description, &tool["inputSchema"].to_string(), None, None);
    !found.poisoning_indicators.is_empty()
}

/// Covers the whole texts, also the part that the screen cuts off.
fn fingerprint(tool: &Value) -> String {
    let read: Map<String, Value> =
        ["name", "title", "description", "inputSchema"].into_iter().map(|key| (key.to_string(), tool[key].clone())).collect();
    let digest = crate::ring::digest::digest(&crate::ring::digest::SHA256, Value::Object(read).to_string().as_bytes());
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn is_hidden(c: char) -> bool {
    // U+200C and U+200D join letters and pictures in ordinary texts.
    matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// One line of readable text. Characters that nobody sees are dropped.
fn clean(raw: &str, max: usize) -> String {
    let seen: String = raw
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !is_hidden(*c))
        .collect();
    let line = seen.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max { line } else { format!("{}...", line.chars().take(max).collect::<String>().trim_end()) }
}

#[cfg(test)]
#[path = "mcp_client_tests.rs"]
mod tests;
