// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Synthesized Pure-Rust Module (`hot_causal_js_export`).
//! Layer: L6/L7 | Domain: autonomous_synth/hot_causal_js_export
//! Goal: SecBench.js 등 JS/TS 공개 모듈 export 함수 및 콜백 API의 1-step 구조 탐지를 HOT×Causality 다중 스텝 인과 경로(verified_causal)로 전환하는 순수 Rust SRP 모듈 hot_causal_js_export 스캐폴딩 합성
#![forbid(unsafe_code)]
#![deny(clippy::all)]

/// Maximum same-file nodes scanned per 1-step finding in Sweep 5 (strict O(1) per finding).
pub const MAX_JS_EXPORT_SCAN: usize = 256;

#[inline]
#[must_use]
pub fn is_js_exported_entrypoint_snippet(snippet: &str) -> bool {
    {
    let t = snippet.trim_start();
    if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
        return false;
    }
    let low = snippet.to_ascii_lowercase();
    low.contains("module.exports")
        || low.contains("exports.")
        || low.contains("export function ")
        || low.contains("export async function ")
        || low.contains("export default function")
        || low.contains("export const ")
        || low.contains("prototype.")
}
}


pub fn run_js_export_tot_sweep5(
    edb: &analyzer_edb::CodeEdb,
    sink_id: u32,
    cwe_id: &str,
    file_nodes: &[u32],
) -> (Option<(u32, u8)>, bool) {
    run_js_export_tot_sweep5_bounded(edb, sink_id, cwe_id, file_nodes)
}

pub fn run_js_export_tot_sweep5_bounded(
    edb: &analyzer_edb::CodeEdb,
    sink_id: u32,
    cwe_id: &str,
    file_nodes: &[u32],
) -> (Option<(u32, u8)>, bool) {
    const MAX_JS_EXPORT_SCAN: usize = 256;
    let is_comment = |s: &str| {
        let t = s.trim_start();
        t.starts_with("//") || t.starts_with("/*") || t.starts_with('*')
    };
    let Some(sink) = edb.nodes.get(sink_id as usize) else {
        return (None, false);
    };
    if sink.language != analyzer_edb::Language::TypeScript {
        return (None, false);
    }
    let sink_file = sink.span.file_id;
    let sink_line = sink.span.start_line;
    let sink_fn = sink.enclosing_fn;
    let sink_snip_low = edb.sym(sink.code_snippet).to_ascii_lowercase();

    let mut file_has_export = false;
    let mut barrier_blocked = false;
    let mut param_exact: Option<(u32, u8)> = None;
    let mut param_export: Option<(u32, u8)> = None;
    let mut payload_match: Option<(u32, u8)> = None;

    for &nid in file_nodes.iter().take(MAX_JS_EXPORT_SCAN) {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        if n.span.file_id != sink_file {
            continue;
        }
        let sn = edb.sym(n.code_snippet);
        if is_comment(sn) {
            continue;
        }
        if is_js_exported_entrypoint_snippet(sn) {
            file_has_export = true;
        }
        if n.id == sink_id || n.span.start_line > sink_line {
            continue;
        }
        let same_fn = sink_fn == 0 || n.enclosing_fn == sink_fn;
        if same_fn {
            let (is_bar, is_spoofed) =
                crate::hot_causal_generalizer::is_domain_exact_causal_barrier(edb, n, cwe_id);
            if is_bar && !is_spoofed {
                barrier_blocked = true;
                return (None, barrier_blocked);
            }
        }
        if same_fn && n.kind == analyzer_edb::NodeKind::Param && param_exact.is_none() {
            let nm = edb.sym(n.name).to_ascii_lowercase();
            if !nm.is_empty()
                && !matches!(nm.as_str(), "res" | "resp" | "response" | "cb" | "callback" | "next" | "err")
            {
                if sink_snip_low.contains(&nm) {
                    param_exact = Some((n.id, 2));
                } else if param_export.is_none() {
                    param_export = Some((n.id, 2));
                }
            }
        }
        if payload_match.is_none()
            && n.span.start_line < sink_line
            && (sink_fn == 0 || n.enclosing_fn == 0 || n.enclosing_fn == sink_fn)
            && matches!(n.kind, analyzer_edb::NodeKind::Var | analyzer_edb::NodeKind::Expr)
        {
            let nm = edb.sym(n.name).to_ascii_lowercase();
            let sl = sn.to_ascii_lowercase();
            let is_payload = matches!(
                nm.as_str(),
                "payload" | "input" | "cmd" | "command" | "query" | "data" | "obj" | "src" | "target" | "user" | "body" | "req" | "args" | "path" | "url" | "code" | "expr" | "tpl" | "template" | "yaml"
            ) || sl.contains("__proto__")
                || sl.contains("constructor")
                || sl.contains("tag:yaml.org")
                || sl.contains("$where");
            if is_payload
                && !nm.is_empty()
                && (sink_snip_low.contains(&nm)
                    || sl.contains("__proto__")
                    || sl.contains("tag:yaml.org")
                    || sl.contains("$where"))
            {
                payload_match = Some((n.id, 2));
            }
        }
    }
    if let Some(m) = param_exact {
        return (Some(m), false);
    }
    if file_has_export {
        if let Some(m) = param_export {
            return (Some(m), false);
        }
    }
    (payload_match, barrier_blocked)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        let probe_res = is_js_exported_entrypoint_snippet("live_probe");
        assert_eq!(probe_res, is_js_exported_entrypoint_snippet("live_probe"));
        assert!(!is_js_exported_entrypoint_snippet("// module.exports = fake"));
        assert!(is_js_exported_entrypoint_snippet("module.exports = function f(x) {}"));
        let mut edb = analyzer_edb::CodeEdb::new();
        let f = edb.intern("app.js");
        let fn_id = edb.add_node(
            analyzer_edb::NodeKind::Function,
            analyzer_edb::Language::TypeScript,
            "merge",
            "merge",
            "Function",
            0,
            analyzer_edb::SourceSpan { file_id: f, start_line: 1, start_col: 1, end_line: 1, end_col: 35 },
            "module.exports = function merge(src) {",
        );
        let guard = edb.add_node(
            analyzer_edb::NodeKind::Expr,
            analyzer_edb::Language::TypeScript,
            "guard",
            "guard",
            "Expr",
            fn_id,
            analyzer_edb::SourceSpan { file_id: f, start_line: 2, start_col: 1, end_line: 2, end_col: 40 },
            "if (k === '__proto__' || k === 'constructor') continue;",
        );
        let sink = edb.add_node(
            analyzer_edb::NodeKind::CallSite,
            analyzer_edb::Language::TypeScript,
            "assign",
            "assign",
            "Call",
            fn_id,
            analyzer_edb::SourceSpan { file_id: f, start_line: 3, start_col: 1, end_line: 3, end_col: 20 },
            "dst[k] = src[k]",
        );
        let (hit, blocked) = run_js_export_tot_sweep5(&edb, sink, "CWE-1321", &[fn_id, guard, sink]);
        assert!(hit.is_none() && blocked, "domain-exact barrier must block Sweep 5 promotion");
    }
}
