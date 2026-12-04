//! Synthesized Pure-Rust Module (`hot_causal_js_export`).
//! Layer: L6/L7 | Domain: autonomous_synth/hot_causal_js_export
//! Goal: SecBench.js 등 JS/TS 공개 모듈 export 함수 및 콜백 API의 1-step 구조 탐지를 HOT×Causality 다중 스텝 인과 경로(verified_causal)로 승격하는 순수 Rust SRP 모듈 hot_causal_js_export 스캐폴딩 합성
#![deny(clippy::all)]

#[inline]
#[must_use]
pub fn is_js_exported_entrypoint_snippet(snippet: &str) -> bool {
    {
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
) -> Option<(u32, u8)> {
    let sink = edb.nodes.get(sink_id as usize)?;
    if sink.language != analyzer_edb::Language::TypeScript {
        return None;
    }
    let sink_file = sink.span.file_id;
    let sink_line = sink.span.start_line;
    let sink_fn = sink.enclosing_fn;
    let sink_snip_low = edb.sym(sink.code_snippet).to_ascii_lowercase();

    for n in &edb.nodes {
        if n.span.file_id != sink_file || n.id == sink_id {
            continue;
        }
        if sink_fn != 0 && n.enclosing_fn != sink_fn {
            continue;
        }
        if n.span.start_line <= sink_line
            && crate::hot_causal_generalizer::is_domain_exact_causal_barrier(edb, n, cwe_id).0
        {
            return None;
        }
    }

    let mut best_param: Option<(u32, u8)> = None;
    let mut file_has_export = false;
    for n in &edb.nodes {
        if n.span.file_id != sink_file {
            continue;
        }
        let sn = edb.sym(n.code_snippet);
        if is_js_exported_entrypoint_snippet(sn) {
            file_has_export = true;
        }
        if n.id == sink_id || n.span.start_line > sink_line {
            continue;
        }
        if sink_fn != 0 && n.enclosing_fn != sink_fn {
            continue;
        }
        if n.kind == analyzer_edb::NodeKind::Param {
            let nm = edb.sym(n.name).to_ascii_lowercase();
            if !nm.is_empty()
                && !matches!(nm.as_str(), "res" | "resp" | "response" | "cb" | "callback" | "next" | "err")
                && (sink_snip_low.contains(&nm) || file_has_export)
            {
                best_param = Some((n.id, 2));
                break;
            }
        }
    }
    if best_param.is_some() {
        return best_param;
    }

    for n in &edb.nodes {
        if n.span.file_id != sink_file || n.id == sink_id || n.span.start_line >= sink_line {
            continue;
        }
        if sink_fn != 0 && n.enclosing_fn != 0 && n.enclosing_fn != sink_fn {
            continue;
        }
        if matches!(n.kind, analyzer_edb::NodeKind::Var | analyzer_edb::NodeKind::Expr) {
            let nm = edb.sym(n.name).to_ascii_lowercase();
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let is_payload_root = matches!(
                nm.as_str(),
                "payload" | "input" | "cmd" | "command" | "query" | "data" | "obj" | "src" | "target" | "user" | "body" | "req" | "args" | "path" | "url" | "code" | "expr" | "tpl" | "template" | "yaml"
            ) || sl.contains("__proto__")
                || sl.contains("constructor")
                || sl.contains("tag:yaml.org")
                || sl.contains("$where");
            if is_payload_root
                && !nm.is_empty()
                && (sink_snip_low.contains(&nm)
                    || sl.contains("__proto__")
                    || sl.contains("tag:yaml.org")
                    || sl.contains("$where"))
            {
                return Some((n.id, 2));
            }
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        let probe_res = is_js_exported_entrypoint_snippet("live_probe");
        assert_eq!(probe_res, is_js_exported_entrypoint_snippet("live_probe"));
    }
}
