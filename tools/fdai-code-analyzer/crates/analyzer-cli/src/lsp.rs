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
const MAX_LSP_DOC_BYTES: usize = 1024 * 1024; // 1 MiB per-document analysis cap
const MAX_OPEN_LSP_DOCS: usize = 256;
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

fn analyze_document_to_lsp_diagnostics(
    uri: &str,
    text: &str,
    state: &mut LspServerState,
) -> Vec<Value> {
    if text.len() > MAX_LSP_DOC_BYTES {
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
            let start_char = (f.col.saturating_sub(1) as usize).min(line_utf16_len);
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
            if text.len() <= MAX_LSP_DOC_BYTES && state.documents.len() < MAX_OPEN_LSP_DOCS {
                state.documents.insert(uri.to_owned(), text.to_owned());
            }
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
            if text.len() <= MAX_LSP_DOC_BYTES {
                state.documents.insert(uri.to_owned(), text.to_owned());
            }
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
            if text.len() <= MAX_LSP_DOC_BYTES {
                state.documents.insert(uri.to_owned(), text.clone());
            }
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
            // Resolve source line from stateful open-document store first (standard LSP), fallback to optional context.sourceLine.
            let stored_line = state
                .documents
                .get(uri)
                .and_then(|doc| doc.lines().nth(line as usize))
                .map(ToOwned::to_owned);
            let source_line = stored_line.unwrap_or_else(|| {
                msg.pointer("/params/context/sourceLine")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            });
            let end_utf16 = source_line.encode_utf16().count();
            let actions = if let Some(fixed) = propose_single_line_fix(rule_id, &source_line) {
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

/// Runs the blocking `Content-Length` JSON-RPC 2.0 LSP event loop over stdin/stdout.
pub fn run_lsp_stdio_server() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut state = LspServerState::default();

    loop {
        let mut content_len: Option<usize> = None;
        loop {
            let Some(header_line) = read_bounded_header_line(&mut reader)? else {
                return Ok(());
            };
            let t = header_line.trim();
            if t.is_empty() {
                break;
            }
            if let Some(v) = t.strip_prefix("Content-Length:") {
                if let Ok(len) = v.trim().parse::<usize>() {
                    content_len = Some(len);
                }
            }
        }
        let Some(len) = content_len else {
            continue;
        };
        if len == 0 || len > MAX_LSP_FRAME_BYTES {
            continue;
        }
        let mut buf = vec![0_u8; len];
        reader.read_exact(&mut buf)?;
        let payload = String::from_utf8_lossy(&buf);
        if payload.contains("\"method\":\"exit\"") || payload.contains("\"method\": \"exit\"") {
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
