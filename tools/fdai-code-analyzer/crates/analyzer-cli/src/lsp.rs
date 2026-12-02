//! Pure-Rust Zero-Dependency Language Server Protocol (LSP) Server (`lsp.rs`, `#![forbid(unsafe_code)]`).
//!
//! Speaks JSON-RPC 2.0 `Content-Length` framing over stdio to deliver real-time IDE security
//! diagnostics (`textDocument/publishDiagnostics`) and AST-verified Quick-Fixes (`textDocument/codeAction`).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::io::{self, BufRead, Read, Write};

use analyzer_datalog_ifds::IncrementalSummaryCache;
use analyzer_edb::{AnalysisBudget, Language};
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::autofix::propose_single_line_fix;

const MAX_LSP_FRAME_BYTES: usize = 4 * 1024 * 1024; // 4 MiB anti-DoS cap

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspDiagnosticItem {
    pub uri: String,
    pub line: u32,
    pub rule_id: String,
    pub message: String,
    pub severity: u8,
}

fn analyze_document_to_lsp_diagnostics(uri: &str, text: &str) -> Vec<Value> {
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
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let mut cache = IncrementalSummaryCache::new();
    let rep = analyze_edb_with_rules(&edb, &mad, &rules, AnalysisBudget::default(), &mut cache);

    rep.findings
        .into_iter()
        .map(|f| {
            let line0 = f.line.saturating_sub(1);
            let sev = if f.severity == "error" { 1 } else { 2 };
            json!({
                "range": {
                    "start": { "line": line0, "character": f.col.saturating_sub(1) },
                    "end": { "line": line0, "character": f.col.saturating_add(40) }
                },
                "severity": sev,
                "code": f.rule_id,
                "source": "fdai-code-analyzer",
                "message": format!("[{}] {}", f.cwe_id, f.message)
            })
        })
        .collect()
}

/// Processes a single JSON-RPC 2.0 LSP message payload and returns an optional response/notification JSON.
#[must_use]
pub fn handle_lsp_jsonrpc_message(payload: &str) -> Option<String> {
    let clean = payload.trim();
    if clean.is_empty() {
        return None;
    }
    let msg: Value = serde_json::from_str(clean).ok()?;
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
            let diags = analyze_document_to_lsp_diagnostics(uri, text);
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
            let diags = analyze_document_to_lsp_diagnostics(uri, text);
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
            let text = msg.pointer("/params/text").and_then(Value::as_str).unwrap_or("");
            let diags = analyze_document_to_lsp_diagnostics(uri, text);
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
            let source_line = msg
                .pointer("/params/context/sourceLine")
                .and_then(Value::as_str)
                .unwrap_or("");
            let actions = if let Some(fixed) = propose_single_line_fix(rule_id, source_line) {
                vec![json!({
                    "title": format!("FDAI Quick-Fix ({rule_id})"),
                    "kind": "quickfix",
                    "edit": {
                        "changes": {
                            uri: [{
                                "range": {
                                    "start": { "line": line, "character": 0 },
                                    "end": { "line": line, "character": source_line.len() }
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

/// Runs the blocking `Content-Length` JSON-RPC 2.0 LSP event loop over stdin/stdout.
pub fn run_lsp_stdio_server() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    loop {
        let mut content_len: Option<usize> = None;
        let mut header_line = String::new();
        loop {
            header_line.clear();
            let n = reader.read_line(&mut header_line)?;
            if n == 0 {
                return Ok(());
            }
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
        if let Some(resp) = handle_lsp_jsonrpc_message(&payload) {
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
        let init_req = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let init_resp = handle_lsp_jsonrpc_message(init_req).unwrap_or_default();
        assert!(init_resp.contains("fdai-code-analyzer-lsp"));
        assert!(init_resp.contains("\"codeActionProvider\":true"));

        let open_notif = r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///app/db.py","languageId":"python","version":1,"text":"def c():\n    return connect('host=db.prod.internal sslmode=disable')\n"}}}"#;
        let diag_resp = handle_lsp_jsonrpc_message(open_notif).unwrap_or_default();
        assert!(diag_resp.contains("textDocument/publishDiagnostics"));
        assert!(diag_resp.contains("fdai-ql/db-postgres-sslmode-disable"));

        let ca_req = r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/codeAction","params":{"textDocument":{"uri":"file:///app/db.py"},"range":{"start":{"line":1,"character":0},"end":{"line":1,"character":50}},"context":{"diagnostics":[{"code":"fdai-ql/db-postgres-sslmode-disable"}],"sourceLine":"    return connect('host=db.prod.internal sslmode=disable')"}}}"#;
        let ca_resp = handle_lsp_jsonrpc_message(ca_req).unwrap_or_default();
        assert!(ca_resp.contains("sslmode=verify-full"));

        assert!(handle_lsp_jsonrpc_message("   ").is_none());
    }
}
