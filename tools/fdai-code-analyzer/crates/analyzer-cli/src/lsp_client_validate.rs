// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Stage 3: External Compiler-Grade LSP Client Validator (`lsp_client_validate.rs`).
//!
//! Speaks JSON-RPC 2.0 `Content-Length` framing to external LSP servers (`clangd`,
//! `rust-analyzer`, `pyright-langserver`, `jdtls`, `typescript-language-server`) for
//! cross-file definition, type hover, and reference resolution. Falls back Fail-Closed
//! to FDAI's Pure-Rust Tier A/B IFDS + SCIP overlay whenever an external server is
//! unavailable or times out (`execution_authority = false`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExternalLspKind {
    Clangd,
    RustAnalyzer,
    Pyright,
    Jdtls,
    TypeScriptServer,
}

impl ExternalLspKind {
    #[must_use]
    pub const fn binary_name(self) -> &'static str {
        match self {
            Self::Clangd => "clangd",
            Self::RustAnalyzer => "rust-analyzer",
            Self::Pyright => "pyright-langserver",
            Self::Jdtls => "jdtls",
            Self::TypeScriptServer => "typescript-language-server",
        }
    }

    #[must_use]
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" => Some(Self::Clangd),
            "rs" => Some(Self::RustAnalyzer),
            "py" | "pyw" => Some(Self::Pyright),
            "java" => Some(Self::Jdtls),
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => Some(Self::TypeScriptServer),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspCandidateQuery {
    pub file_uri: String,
    pub language_ext: String,
    pub symbol_name: String,
    pub line: u32,
    pub character: u32,
    pub expected_type_hint: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspValidationReceipt {
    pub lsp_server: String,
    pub lsp_available: bool,
    pub fallback_to_pure_rust_ifds_scip: bool,
    pub definition_resolved: bool,
    pub resolved_type_signature: Option<String>,
    pub false_positive_refuted: bool,
    pub refutation_reason: Option<String>,
    pub execution_authority: bool,
}

#[must_use]
pub fn encode_lsp_jsonrpc_frame(payload: &Value) -> Vec<u8> {
    let body = payload.to_string();
    format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
}

pub fn decode_lsp_jsonrpc_frame<R: Read>(reader: &mut BufReader<R>) -> Result<Value, String> {
    let mut content_len: Option<usize> = None;
    let mut header_lines = 0_usize;
    loop {
        header_lines += 1;
        if header_lines > 16 {
            return Err(String::from("too many LSP header lines"));
        }
        let mut line = String::new();
        let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err(String::from("unexpected EOF in LSP headers"));
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(val) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            let parsed = val.trim().parse::<usize>().map_err(|e| e.to_string())?;
            if parsed > 2 * 1024 * 1024 {
                return Err(String::from("LSP frame exceeds 2 MiB safety cap"));
            }
            content_len = Some(parsed);
        }
    }
    let len = content_len.ok_or_else(|| String::from("missing Content-Length header"))?;
    let mut buf = vec![0_u8; len];
    reader.read_exact(&mut buf).map_err(|e| e.to_string())?;
    serde_json::from_slice(&buf).map_err(|e| e.to_string())
}

#[must_use]
pub fn evaluate_lsp_responses(
    lsp_name: &str,
    query: &LspCandidateQuery,
    definition_resp: Option<&Value>,
    hover_resp: Option<&Value>,
) -> LspValidationReceipt {
    let def_resolved = definition_resp
        .and_then(|v| v.get("result"))
        .is_some_and(|r| !r.is_null() && (!r.is_array() || !r.as_array().is_some_and(Vec::is_empty)));

    let hover_text = hover_resp
        .and_then(|v| v.pointer("/result/contents/value").or_else(|| v.pointer("/result/contents")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let mut fp_refuted = false;
    let mut reason = None;

    if let Some(ref sig) = hover_text {
        let low = sig.to_ascii_lowercase();
        if low.contains("sanitizedstring")
            || low.contains("preparedstatement")
            || low.contains("const &'static str")
            || low.contains("safehtml")
        {
            fp_refuted = true;
            reason = Some(format!("LSP hover proved safe typed value: {sig}"));
        } else if !query.expected_type_hint.is_empty()
            && low.contains("compile_time_constant")
        {
            fp_refuted = true;
            reason = Some(String::from("LSP hover proved compile-time constant expression"));
        }
    } else if !def_resolved {
        reason = Some(String::from("LSP definition unresolved; keeping fail-closed candidate"));
    }

    LspValidationReceipt {
        lsp_server: lsp_name.to_owned(),
        lsp_available: true,
        fallback_to_pure_rust_ifds_scip: false,
        definition_resolved: def_resolved,
        resolved_type_signature: hover_text,
        false_positive_refuted: fp_refuted,
        refutation_reason: reason,
        execution_authority: false,
    }
}

/// Reads bounded JSON-RPC 2.0 frames until a response matching `expected_id` arrives,
/// safely skipping asynchronous server notifications (`window/logMessage`, `$/progress`).
pub fn read_lsp_response_for_id<R: Read>(
    reader: &mut BufReader<R>,
    expected_id: u64,
    max_frames: usize,
) -> Result<Value, String> {
    for _ in 0..max_frames.max(1) {
        let msg = decode_lsp_jsonrpc_frame(reader)?;
        if msg.get("id").and_then(Value::as_u64) == Some(expected_id) {
            return Ok(msg);
        }
    }
    Err(format!("lsp response id={expected_id} not received within {max_frames} frames"))
}

/// Executes a full bounded JSON-RPC 2.0 LSP validation session over arbitrary `Read`/`Write`
/// pipes (`initialize` -> `textDocument/definition` -> `textDocument/hover` -> `shutdown`).
pub fn run_lsp_validation_session_over_io<R: Read, W: Write>(
    lsp_name: &str,
    query: &LspCandidateQuery,
    reader: &mut BufReader<R>,
    writer: &mut W,
) -> Result<LspValidationReceipt, String> {
    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "processId": null, "rootUri": null, "capabilities": {} }
    });
    writer.write_all(&encode_lsp_jsonrpc_frame(&init_req)).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;
    let _init_resp = read_lsp_response_for_id(reader, 1, 16)?;

    let def_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "textDocument/definition",
        "params": {
            "textDocument": { "uri": query.file_uri },
            "position": { "line": query.line, "character": query.character }
        }
    });
    writer.write_all(&encode_lsp_jsonrpc_frame(&def_req)).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;
    let def_resp = read_lsp_response_for_id(reader, 2, 16)?;

    let hover_req = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "textDocument/hover",
        "params": {
            "textDocument": { "uri": query.file_uri },
            "position": { "line": query.line, "character": query.character }
        }
    });
    writer.write_all(&encode_lsp_jsonrpc_frame(&hover_req)).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;
    let hover_resp = read_lsp_response_for_id(reader, 3, 16)?;

    let shutdown_req = json!({ "jsonrpc": "2.0", "id": 4, "method": "shutdown", "params": null });
    let _ = writer.write_all(&encode_lsp_jsonrpc_frame(&shutdown_req));
    let _ = writer.flush();

    Ok(evaluate_lsp_responses(lsp_name, query, Some(&def_resp), Some(&hover_resp)))
}

#[must_use]
pub fn validate_candidate_with_lsp_or_fallback(
    query: &LspCandidateQuery,
    allow_spawn_external: bool,
) -> LspValidationReceipt {
    let Some(kind) = ExternalLspKind::from_extension(&query.language_ext) else {
        return LspValidationReceipt {
            lsp_server: String::from("none"),
            lsp_available: false,
            fallback_to_pure_rust_ifds_scip: true,
            definition_resolved: false,
            resolved_type_signature: None,
            false_positive_refuted: false,
            refutation_reason: Some(String::from("no_external_lsp_for_extension_fallback_ifds")),
            execution_authority: false,
        };
    };

    let bin = kind.binary_name();
    if !allow_spawn_external {
        return LspValidationReceipt {
            lsp_server: bin.to_owned(),
            lsp_available: false,
            fallback_to_pure_rust_ifds_scip: true,
            definition_resolved: false,
            resolved_type_signature: None,
            false_positive_refuted: false,
            refutation_reason: Some(String::from("offline_mode_pure_rust_ifds_scip_fallback")),
            execution_authority: false,
        };
    }

    let spawn_res = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();

    let Ok(mut child) = spawn_res else {
        return LspValidationReceipt {
            lsp_server: bin.to_owned(),
            lsp_available: false,
            fallback_to_pure_rust_ifds_scip: true,
            definition_resolved: false,
            resolved_type_signature: None,
            false_positive_refuted: false,
            refutation_reason: Some(format!("external_lsp_unavailable:{bin}_fallback_ifds")),
            execution_authority: false,
        };
    };

    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return LspValidationReceipt {
            lsp_server: bin.to_owned(),
            lsp_available: false,
            fallback_to_pure_rust_ifds_scip: true,
            definition_resolved: false,
            resolved_type_signature: None,
            false_positive_refuted: false,
            refutation_reason: Some(String::from("external_lsp_pipe_unavailable_fallback_ifds")),
            execution_authority: false,
        };
    };

    let (tx, rx) = std::sync::mpsc::channel();
    let bin_owned = bin.to_owned();
    let query_cloned = query.clone();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let res = run_lsp_validation_session_over_io(&bin_owned, &query_cloned, &mut reader, &mut stdin);
        let _ = tx.send(res);
    });

    match rx.recv_timeout(std::time::Duration::from_millis(1_500)) {
        Ok(Ok(receipt)) => {
            let _ = child.kill();
            let _ = child.wait();
            receipt
        }
        Ok(Err(_)) | Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            LspValidationReceipt {
                lsp_server: bin.to_owned(),
                lsp_available: true,
                fallback_to_pure_rust_ifds_scip: true,
                definition_resolved: false,
                resolved_type_signature: None,
                false_positive_refuted: false,
                refutation_reason: Some(String::from("bounded_timeout_or_protocol_error_fallback_ifds")),
                execution_authority: false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn lsp_client_validate_roundtrips_jsonrpc_refutes_safe_types_and_falls_back_cleanly() {
        let hover_msg = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "contents": { "kind": "markdown", "value": "PreparedStatement query_handle" }
            }
        });
        let framed = encode_lsp_jsonrpc_frame(&hover_msg);
        let mut reader = BufReader::new(Cursor::new(framed));
        let decoded = decode_lsp_jsonrpc_frame(&mut reader).expect("decode jsonrpc");
        assert_eq!(decoded, hover_msg);

        let def_msg = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "result": [{ "uri": "file:///app/db.java", "range": { "start": { "line": 10, "character": 4 } } }]
        });
        let q = LspCandidateQuery {
            file_uri: String::from("file:///app/db.java"),
            language_ext: String::from("java"),
            symbol_name: String::from("query_handle"),
            line: 18,
            character: 12,
            expected_type_hint: String::from("String"),
        };

        let receipt = evaluate_lsp_responses("jdtls", &q, Some(&def_msg), Some(&decoded));
        assert!(receipt.definition_resolved);
        assert!(receipt.false_positive_refuted);
        assert!(!receipt.execution_authority);

        let fb = validate_candidate_with_lsp_or_fallback(&q, false);
        assert!(fb.fallback_to_pure_rust_ifds_scip);
        assert!(!fb.execution_authority);
        assert_eq!(ExternalLspKind::from_extension("cpp"), Some(ExternalLspKind::Clangd));
        assert_eq!(ExternalLspKind::from_extension("rs"), Some(ExternalLspKind::RustAnalyzer));

        let mut server_out = Vec::new();
        server_out.extend(encode_lsp_jsonrpc_frame(&json!({"jsonrpc":"2.0","method":"window/logMessage","params":{"type":3,"message":"booting"}})));
        server_out.extend(encode_lsp_jsonrpc_frame(&json!({"jsonrpc":"2.0","id":1,"result":{"capabilities":{}}})));
        server_out.extend(encode_lsp_jsonrpc_frame(&json!({"jsonrpc":"2.0","method":"$/progress","params":{"token":"idx"}})));
        server_out.extend(encode_lsp_jsonrpc_frame(&json!({"jsonrpc":"2.0","id":2,"result":[{"uri":"file:///app/db.java","range":{"start":{"line":10,"character":4}}}]})));
        server_out.extend(encode_lsp_jsonrpc_frame(&json!({"jsonrpc":"2.0","id":3,"result":{"contents":{"kind":"markdown","value":"PreparedStatement query_handle"}}})));
        let mut rdr = BufReader::new(Cursor::new(server_out));
        let mut req_sink = Vec::new();
        let sess = run_lsp_validation_session_over_io("jdtls", &q, &mut rdr, &mut req_sink)
            .expect("full lsp session roundtrip skipping async notifications");
        assert!(sess.definition_resolved && sess.false_positive_refuted && !sess.execution_authority);
        let sent_text = String::from_utf8_lossy(&req_sink);
        assert!(sent_text.contains("\"method\":\"initialize\""));
        assert!(sent_text.contains("\"method\":\"textDocument/definition\""));
        assert!(sent_text.contains("\"method\":\"textDocument/hover\""));
        assert!(sent_text.contains("\"method\":\"shutdown\""));
    }
}
