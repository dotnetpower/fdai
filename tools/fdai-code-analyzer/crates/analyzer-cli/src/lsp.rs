// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Zero-Dependency Language Server Protocol (LSP) Server (`lsp.rs`, `#![forbid(unsafe_code)]`).
//!
//! Speaks JSON-RPC 2.0 `Content-Length` framing over stdio to deliver real-time IDE security
//! diagnostics (`textDocument/publishDiagnostics`) and AST-verified Quick-Fixes (`textDocument/codeAction`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::io::{self, BufRead, Read, Write};
use std::sync::OnceLock;

use analyzer_datalog_ifds::IncrementalSummaryCache;
use analyzer_edb::{sha256_hex, AnalysisBudget, Language};
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, FlowRuleSpec, MadCatalog};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::autofix::propose_single_line_fix;

const MAX_LSP_FRAME_BYTES: usize = 4 * 1024 * 1024; // 4 MiB anti-DoS frame cap
const MAX_LSP_HEADER_LINE_BYTES: usize = 8 * 1024; // 8 KiB anti-OOM header-line cap (RT-ML-02)
const MAX_LSP_HEADERS: usize = 16; // Anti-Slowloris header count cap (`R2B-06`)
const MAX_LSP_TOTAL_HEADER_BYTES: usize = 16 * 1024; // Anti-Slowloris total header bytes cap (`R2B-06`)
const MAX_LSP_DOC_BYTES: usize = 1024 * 1024; // 1 MiB per-document analysis cap
const MAX_LSP_URI_BYTES: usize = 4_096; // Anti-OOM URI key cap (`R2B-05`)
const MAX_OPEN_LSP_DOCS: usize = 256;
const MAX_TOTAL_LSP_DOC_BYTES: usize = 32 * 1024 * 1024; // 32 MiB global document buffer cap (`R2B-05`)
const MAX_LSP_SUMMARY_ENTRIES: usize = 4_096; // Bounded summary cache anti-OOM cap (`RT-SG-10`)

fn shared_lsp_catalog() -> &'static (MadCatalog, Vec<FlowRuleSpec>) {
    static CATALOG: OnceLock<(MadCatalog, Vec<FlowRuleSpec>)> = OnceLock::new();
    CATALOG.get_or_init(|| (MadCatalog::builtin_default(), default_flow_rules()))
}

/// Stateful bounded open-document buffer + Delta SHA-256 diagnostic & IFDS summary cache (`Sub-5ms LSP`).
#[derive(Clone, Debug, Default)]
pub struct LspServerState {
    pub documents: BTreeMap<String, String>,
    pub summary_cache: IncrementalSummaryCache,
    /// Per-URI `(content_sha256, cached_diagnostics)` for instant 0.01ms unchanged re-analysis.
    pub diag_cache: BTreeMap<String, (String, Vec<Value>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspDiagnosticItem {
    pub uri: String,
    pub line: u32,
    pub rule_id: String,
    pub message: String,
    pub severity: u8,
}

/// Validates an incoming LSP document URI against path traversal (`..`), null bytes,
/// UNC network paths, and non-local remote schemes (`CA-RT-35`).
#[must_use]
pub fn is_safe_lsp_uri(uri: &str) -> bool {
    if uri.is_empty() || uri.len() > MAX_LSP_URI_BYTES || uri.contains('\0') {
        return false;
    }
    let low = uri.to_ascii_lowercase();
    if low.starts_with("http://")
        || low.starts_with("https://")
        || low.starts_with("ftp://")
        || low.starts_with("ssh://")
        || low.starts_with("\\\\")
        || low.starts_with("file:////")
    {
        return false;
    }
    let path_part = uri.strip_prefix("file://").unwrap_or(uri);
    !path_part
        .split(['/', '\\'])
        .any(|seg| seg == ".." || seg.eq_ignore_ascii_case("%2e%2e"))
}

/// Bounded document insertion helper enforced across `didOpen`, `didChange`, and `didSave` (`R2B-05`):
/// caps URI length (`<= 4096`), document count (`<= 256`), and total buffered bytes (`<= 32 MiB`)!
fn insert_bounded_lsp_doc(state: &mut LspServerState, uri: &str, text: &str) {
    if !is_safe_lsp_uri(uri) || text.len() > MAX_LSP_DOC_BYTES {
        return;
    }
    if !state.documents.contains_key(uri) {
        while state.documents.len() >= MAX_OPEN_LSP_DOCS {
            if let Some((evicted_uri, _)) = state.documents.pop_first() {
                state.diag_cache.remove(&evicted_uri);
            } else {
                break;
            }
        }
    }
    state.documents.insert(uri.to_owned(), text.to_owned());
    let mut total_bytes: usize = state.documents.iter().map(|(k, v)| k.len() + v.len()).sum();
    while total_bytes > MAX_TOTAL_LSP_DOC_BYTES && state.documents.len() > 1 {
        let evict_key = state
            .documents
            .keys()
            .find(|k| k.as_str() != uri)
            .cloned();
        let Some(ek) = evict_key else {
            break;
        };
        if let Some(ev) = state.documents.remove(&ek) {
            total_bytes = total_bytes.saturating_sub(ek.len() + ev.len());
            state.diag_cache.remove(&ek);
        }
    }
}

/// Converts a 1-based UTF-8 byte column into a 0-based LSP UTF-16 code-unit offset (`R2B-06`).
fn byte_col_to_utf16(line_txt: &str, col_1based: u32) -> usize {
    let target_byte = (col_1based.saturating_sub(1) as usize).min(line_txt.len());
    let mut safe_end = target_byte;
    while safe_end > 0 && !line_txt.is_char_boundary(safe_end) {
        safe_end -= 1;
    }
    line_txt[..safe_end].encode_utf16().count()
}

fn analyze_document_to_lsp_diagnostics(
    uri: &str,
    text: &str,
    state: &mut LspServerState,
) -> Vec<Value> {
    if text.len() > MAX_LSP_DOC_BYTES {
        // Explicit fail-closed warning diagnostic instead of silent empty array (`R2B-05`)!
        return vec![json!({
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": 0, "character": 0 }
            },
            "severity": 2,
            "code": "fdai-ql/lsp-document-too-large",
            "source": "fdai-code-analyzer",
            "message": format!("Document size ({} bytes) exceeded MAX_LSP_DOC_BYTES ({MAX_LSP_DOC_BYTES}); security analysis truncated", text.len())
        })];
    }
    if !is_safe_lsp_uri(uri) {
        return Vec::new();
    }
    let digest = sha256_hex(text.as_bytes());
    if let Some((prev_digest, cached)) = state.diag_cache.get(uri) {
        if prev_digest == &digest {
            return cached.clone();
        }
    }
    let path_str = uri.strip_prefix("file://").unwrap_or(uri);
    let Some(lang) = Language::from_path(path_str) else {
        return Vec::new();
    };
    let unit = SourceUnit {
        path: path_str.to_owned(),
        content: text.to_owned(),
        language: lang,
    };
    let edb = extract_units_to_edb(&[unit]);
    let (mad, rules) = shared_lsp_catalog();
    if state.summary_cache.len() >= MAX_LSP_SUMMARY_ENTRIES {
        state.summary_cache = IncrementalSummaryCache::new();
    }
    let budget = AnalysisBudget {
        timeout_ms: 2_000,
        ..AnalysisBudget::default()
    };
    let rep = analyze_edb_with_rules(&edb, mad, rules, budget, &mut state.summary_cache);
    let lines: Vec<&str> = text.lines().collect();

    let diags: Vec<Value> = rep
        .findings
        .into_iter()
        .map(|f| {
            let line0 = f.line.saturating_sub(1);
            let line_txt = lines.get(line0 as usize).copied().unwrap_or("");
            let line_utf16_len = line_txt.encode_utf16().count();
            let start_char = byte_col_to_utf16(line_txt, f.col).min(line_utf16_len);
            let sev = if f.severity == "error" { 1 } else { 2 };
            json!({
                "range": {
                    "start": { "line": line0, "character": start_char },
                    "end": { "line": line0, "character": line_utf16_len.max(start_char) }
                },
                "severity": sev,
                "code": f.rule_id,
                "source": "fdai-code-analyzer",
                "message": format!("[{}] {}", f.cwe_id, f.message)
            })
        })
        .collect();
    if state.diag_cache.len() >= MAX_OPEN_LSP_DOCS && !state.diag_cache.contains_key(uri) {
        let _ = state.diag_cache.pop_first();
    }
    state.diag_cache.insert(uri.to_owned(), (digest, diags.clone()));
    diags
}

/// Processes a single JSON-RPC 2.0 LSP message statelessly (convenience wrapper over `LspServerState`).
#[must_use]
pub fn handle_lsp_jsonrpc_message(payload: &str) -> Option<String> {
    let mut state = LspServerState::default();
    handle_lsp_jsonrpc_with_state(payload, &mut state)
}

/// Processes a single JSON-RPC 2.0 LSP message against the stateful open-document store (`RT-ML-13`, `RT-ML-22`).
#[must_use]
pub fn handle_lsp_jsonrpc_with_state(payload: &str, state: &mut LspServerState) -> Option<String> {
    let clean = payload.trim();
    if clean.is_empty() {
        return None;
    }
    let msg: Value = match serde_json::from_str(clean) {
        Ok(v) => v,
        Err(_) => {
            let err = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {
                    "code": -32700,
                    "message": "Parse error: invalid JSON-RPC payload"
                }
            });
            return serde_json::to_string(&err).ok();
        }
    };
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let id = msg.get("id").cloned();

    match method {
        "initialize" => {
            let resp = json!({
                "jsonrpc": "2.0",
                "id": id.unwrap_or(Value::Null),
                "result": {
                    "capabilities": {
                        "textDocumentSync": 1,
                        "codeActionProvider": true
                    },
                    "serverInfo": {
                        "name": "fdai-code-analyzer-lsp",
                        "version": "0.1.0"
                    }
                }
            });
            serde_json::to_string(&resp).ok()
        }
        "shutdown" => {
            let resp = json!({
                "jsonrpc": "2.0",
                "id": id.unwrap_or(Value::Null),
                "result": Value::Null
            });
            serde_json::to_string(&resp).ok()
        }
        "textDocument/didOpen" => {
            let td = msg.pointer("/params/textDocument")?;
            let uri = td.get("uri").and_then(Value::as_str)?;
            let text = td.get("text").and_then(Value::as_str).unwrap_or("");
            insert_bounded_lsp_doc(state, uri, text);
            let diags = analyze_document_to_lsp_diagnostics(uri, text, state);
            let notif = json!({
                "jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {
                    "uri": uri,
                    "diagnostics": diags
                }
            });
            serde_json::to_string(&notif).ok()
        }
        "textDocument/didChange" => {
            let uri = msg.pointer("/params/textDocument/uri").and_then(Value::as_str)?;
            let text = msg
                .pointer("/params/contentChanges/0/text")
                .and_then(Value::as_str)
                .unwrap_or("");
            insert_bounded_lsp_doc(state, uri, text);
            let diags = analyze_document_to_lsp_diagnostics(uri, text, state);
            let notif = json!({
                "jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {
                    "uri": uri,
                    "diagnostics": diags
                }
            });
            serde_json::to_string(&notif).ok()
        }
        "textDocument/didSave" => {
            let uri = msg.pointer("/params/textDocument/uri").and_then(Value::as_str)?;
            let text = msg
                .pointer("/params/text")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| state.documents.get(uri).cloned())
                .unwrap_or_default();
            insert_bounded_lsp_doc(state, uri, &text);
            let diags = analyze_document_to_lsp_diagnostics(uri, &text, state);
            let notif = json!({
                "jsonrpc": "2.0",
                "method": "textDocument/publishDiagnostics",
                "params": {
                    "uri": uri,
                    "diagnostics": diags
                }
            });
            serde_json::to_string(&notif).ok()
        }
        "textDocument/didClose" => {
            if let Some(uri) = msg.pointer("/params/textDocument/uri").and_then(Value::as_str) {
                state.documents.remove(uri);
                state.diag_cache.remove(uri);
                let notif = json!({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": {
                        "uri": uri,
                        "diagnostics": []
                    }
                });
                return serde_json::to_string(&notif).ok();
            }
            None
        }
        "textDocument/codeAction" => {
            let uri = msg.pointer("/params/textDocument/uri").and_then(Value::as_str).unwrap_or("");
            let line = msg
                .pointer("/params/range/start/line")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let rule_id = msg
                .pointer("/params/context/diagnostics/0/code")
                .and_then(Value::as_str)
                .unwrap_or("");
            // Restrict WorkspaceEdit generation strictly to currently open documents in `state.documents` (`R2B-06`)!
            // Unopened arbitrary URIs (e.g., `file:///etc/ssh/sshd_config` with injected `sourceLine`) return empty actions.
            let stored_line = state
                .documents
                .get(uri)
                .and_then(|doc| doc.lines().nth(line as usize))
                .map(ToOwned::to_owned);
            let actions = if let Some(source_line) = stored_line {
                let end_utf16 = source_line.encode_utf16().count();
                if let Some(fixed) = propose_single_line_fix(rule_id, &source_line) {
                    vec![json!({
                        "title": format!("FDAI Quick-Fix ({rule_id})"),
                        "kind": "quickfix",
                        "edit": {
                            "changes": {
                                uri: [{
                                    "range": {
                                        "start": { "line": line, "character": 0 },
                                        "end": { "line": line, "character": end_utf16 }
                                    },
                                    "newText": fixed
                                }]
                            }
                        }
                    })]
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            let resp = json!({
                "jsonrpc": "2.0",
                "id": id.unwrap_or(Value::Null),
                "result": actions
            });
            serde_json::to_string(&resp).ok()
        }
        _ => None,
    }
}

/// Reads a single LSP header line up to `MAX_LSP_HEADER_LINE_BYTES` to prevent unbounded OOM DoS (`RT-ML-02`).
fn read_bounded_header_line<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let mut buf = Vec::with_capacity(64);
    let mut byte = [0_u8; 1];
    loop {
        match reader.read(&mut byte)? {
            0 => {
                if buf.is_empty() {
                    return Ok(None);
                }
                break;
            }
            _ => {
                buf.push(byte[0]);
                if byte[0] == b'\n' {
                    break;
                }
                if buf.len() > MAX_LSP_HEADER_LINE_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "LSP header line exceeded MAX_LSP_HEADER_LINE_BYTES",
                    ));
                }
            }
        }
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

/// Project Aegis Core 8.0 (`WB-07`): Strictly checks parsed JSON-RPC top-level `method == "exit"`
/// instead of substring matching so opening a malicious source file containing `"method":"exit"`
/// inside `params.textDocument.text` can NEVER remotely terminate the LSP server!
#[must_use]
pub fn is_lsp_exit_notification(payload: &str) -> bool {
    serde_json::from_str::<Value>(payload)
        .ok()
        .and_then(|v| v.get("method").and_then(Value::as_str).map(|m| m == "exit"))
        .unwrap_or(false)
}

/// Parses RFC-strict LSP `Content-Length` headers (`Project Aegis Core 9.0` / `R2B-06`):
/// - Caps header count (`<= 16`) and total header bytes (`<= 16 KiB`) against Slowloris floods
/// - Requires strict empty CRLF/LF terminator (`"\r\n"` or `"\n"`, rejecting `"   \r\n"`)
/// - Rejects non-empty lines lacking `:` and duplicate `Content-Length` headers
/// - Requires pure ASCII digits for `Content-Length` (rejecting `+42`)
pub fn parse_lsp_frame_length<R: BufRead>(reader: &mut R) -> io::Result<Option<usize>> {
    let mut content_len: Option<usize> = None;
    let mut header_count = 0_usize;
    let mut total_header_bytes = 0_usize;
    loop {
        let Some(header_line) = read_bounded_header_line(reader)? else {
            return if header_count > 0 {
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "truncated LSP header block",
                ))
            } else {
                Ok(None)
            };
        };
        total_header_bytes = total_header_bytes.saturating_add(header_line.len());
        if total_header_bytes > MAX_LSP_TOTAL_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "LSP header block exceeded MAX_LSP_TOTAL_HEADER_BYTES",
            ));
        }
        if header_line == "\r\n" || header_line == "\n" {
            break;
        }
        header_count += 1;
        if header_count > MAX_LSP_HEADERS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "LSP header count exceeded MAX_LSP_HEADERS (anti-Slowloris)",
            ));
        }
        let t = header_line.trim_end_matches(['\r', '\n']);
        let Some((k, v)) = t.split_once(':') else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "malformed LSP header line missing ':' (anti-desync)",
            ));
        };
        if k.trim().eq_ignore_ascii_case("content-length") {
            let v_trim = v.trim();
            if v_trim.is_empty() || !v_trim.bytes().all(|b| b.is_ascii_digit()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid non-digit Content-Length value (rejecting signed/malformed)",
                ));
            }
            let len = v_trim.parse::<usize>().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "Content-Length overflow")
            })?;
            if content_len.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "duplicate Content-Length header rejected (anti-smuggling)",
                ));
            }
            content_len = Some(len);
        }
    }
    let Some(len) = content_len else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing Content-Length header",
        ));
    };
    if len == 0 || len > MAX_LSP_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "LSP Content-Length out of bounds (anti-desync/DoS)",
        ));
    }
    Ok(Some(len))
}

/// Runs the blocking `Content-Length` JSON-RPC 2.0 LSP event loop over stdin/stdout.
pub fn run_lsp_stdio_server() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut state = LspServerState::default();

    loop {
        let Some(len) = parse_lsp_frame_length(&mut reader)? else {
            return Ok(());
        };
        let mut buf = vec![0_u8; len];
        reader.read_exact(&mut buf)?;
        let payload = String::from_utf8_lossy(&buf);
        if is_lsp_exit_notification(&payload) {
            return Ok(());
        }
        if let Some(resp) = handle_lsp_jsonrpc_with_state(&payload, &mut state) {
            write!(writer, "Content-Length: {}\r\n\r\n{}", resp.len(), resp)?;
            writer.flush()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_handles_initialize_did_open_diagnostics_code_action_and_shutdown() {
        let mut state = LspServerState::default();
        let init_req = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let init_resp = handle_lsp_jsonrpc_with_state(init_req, &mut state).unwrap_or_default();
        assert!(init_resp.contains("fdai-code-analyzer-lsp"));
        assert!(init_resp.contains("\"codeActionProvider\":true"));

        let open_notif = r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///app/db.py","languageId":"python","version":1,"text":"def c():\n    return connect('host=db.prod.internal sslmode=disable') # 한글\n"}}}"#;
        let diag_resp = handle_lsp_jsonrpc_with_state(open_notif, &mut state).unwrap_or_default();
        assert!(diag_resp.contains("textDocument/publishDiagnostics"));
        assert!(diag_resp.contains("fdai-ql/db-postgres-sslmode-disable"));

        // Standard LSP codeAction WITHOUT non-standard sourceLine resolves from stateful buffer!
        let ca_req = r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/codeAction","params":{"textDocument":{"uri":"file:///app/db.py"},"range":{"start":{"line":1,"character":0},"end":{"line":1,"character":50}},"context":{"diagnostics":[{"code":"fdai-ql/db-postgres-sslmode-disable"}]}}}"#;
        let ca_resp = handle_lsp_jsonrpc_with_state(ca_req, &mut state).unwrap_or_default();
        assert!(ca_resp.contains("sslmode=verify-full"));

        // didClose evicts document from memory and clears diagnostics
        let close_notif = r#"{"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":"file:///app/db.py"}}}"#;
        let close_resp = handle_lsp_jsonrpc_with_state(close_notif, &mut state).unwrap_or_default();
        assert!(close_resp.contains("\"diagnostics\":[]"));
        assert!(!state.documents.contains_key("file:///app/db.py"));

        // Malformed JSON returns JSON-RPC -32700 parse error
        let bad = handle_lsp_jsonrpc_with_state("{invalid", &mut state).unwrap_or_default();
        assert!(bad.contains("-32700"));
        assert!(handle_lsp_jsonrpc_message("   ").is_none());
    }

    #[test]
    fn lsp_delta_cache_reuses_unchanged_and_invalidates_on_change_and_close() {
        let mut state = LspServerState::default();
        let open = r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///app/t.py","languageId":"python","version":1,"text":"def c():\n    return connect('host=db sslmode=disable')\n"}}}"#;
        let r1 = handle_lsp_jsonrpc_with_state(open, &mut state).unwrap_or_default();
        assert!(r1.contains("sslmode-disable"));
        assert!(state.diag_cache.contains_key("file:///app/t.py"));

        let save = r#"{"jsonrpc":"2.0","method":"textDocument/didSave","params":{"textDocument":{"uri":"file:///app/t.py"}}}"#;
        let r2 = handle_lsp_jsonrpc_with_state(save, &mut state).unwrap_or_default();
        assert_eq!(r1, r2);

        let chg = r#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///app/t.py","version":2},"contentChanges":[{"text":"def c():\n    return connect('host=db sslmode=verify-full')\n"}]}}"#;
        let r3 = handle_lsp_jsonrpc_with_state(chg, &mut state).unwrap_or_default();
        assert!(r3.contains("\"diagnostics\":[]"));

        let close = r#"{"jsonrpc":"2.0","method":"textDocument/didClose","params":{"textDocument":{"uri":"file:///app/t.py"}}}"#;
        let _ = handle_lsp_jsonrpc_with_state(close, &mut state);
        assert!(!state.diag_cache.contains_key("file:///app/t.py"));
    }
}
