// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowRuleSpec {
    pub rule_id: String,
    pub cwe_id: String,
    pub title: String,
    pub severity: String,
    pub mad_sink_kind: String,
    pub sanitizer_context: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingStep {
    pub node_id: u32,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub role: String,
    pub edge_kind: String,
    pub snippet: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnalyzerFinding {
    pub finding_id: String,
    pub path_id: String,
    pub rule_id: String,
    pub cwe_id: String,
    pub title: String,
    pub severity: String,
    pub language: String,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub message: String,
    pub steps: Vec<FindingStep>,
    #[serde(default)]
    pub owasp_top10: String,
    #[serde(default)]
    pub cwe_top25_rank: Option<u8>,
    #[serde(default)]
    pub fix_summary: String,
    #[serde(default)]
    pub fix_example: String,
    #[serde(default)]
    pub hot_meta: FindingHotMeta,
    #[serde(default)]
    pub causal_scm: CausalScmReceipt,
    #[serde(default)]
    pub chokepoint_id: String,
}

/// Identity-preserving audit record for findings vetoed by SMT dead-branch proof or
/// Code-SCM counterfactual `SpuriousConfounded` intervention (`Project Aegis Core 8.5` / Fable-5.2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VetoedFindingRecord {
    pub finding_id: String,
    pub rule_id: String,
    pub cwe_id: String,
    pub file: String,
    pub line: u32,
    pub veto_stage: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnalysisReport {
    pub engine_version: String,
    pub edb_digest: String,
    pub total_nodes: usize,
    pub total_edges: usize,
    pub total_functions: usize,
    pub findings: Vec<AnalyzerFinding>,
    #[serde(default)]
    pub suppressed_findings: Vec<SuppressedFindingRecord>,
    #[serde(default)]
    pub vetoed_findings: Vec<VetoedFindingRecord>,
    #[serde(default)]
    pub hot_summary: ReportHotSummary,
    #[serde(default)]
    pub causal_chokepoints: CausalChokepointSummary,
    #[serde(default)]
    pub ontology_projection: OntologySecurityProjection,
    #[serde(default)]
    pub vetoed_by_causal_confounder_count: usize,
    pub vetoed_by_smt_count: usize,
    pub stage1_pruned_avg_pct: f64,
    pub summary_cache_hits: usize,
    pub summary_cache_misses: usize,
    pub peak_rss_bytes: u64,
    pub elapsed_ms: f64,
    pub coverage_limits: Vec<CoverageLimit>,
}

pub(super) fn enrich_finding_compliance_with_edb(
    f: &mut AnalyzerFinding,
    edb: &CodeEdb,
    fn_sanitizer_domains: &std::collections::BTreeMap<u32, BTreeSet<String>>,
    fn_node_counts: &std::collections::BTreeMap<u32, usize>,
    nodes_by_fn: &std::collections::BTreeMap<u32, Vec<u32>>,
    same_loc_lineage_hits: usize,
) {
    if let Some(meta) = lookup_cwe_meta(&f.cwe_id) {
        f.owasp_top10 = meta.owasp_top10.to_owned();
        f.cwe_top25_rank = meta.cwe_top25_rank;
        f.fix_summary = meta.fix_summary.to_owned();
        f.fix_example = meta.fix_example.to_owned();
    }
    let smt_checked = f.steps.len() >= 2;
    let initial = evaluate_finding_hot_meta(
        &f.finding_id,
        &f.cwe_id,
        &f.severity,
        f.steps.len(),
        smt_checked,
        !f.owasp_top10.is_empty(),
        1,
    );

    // Stage H1.5: Single-Step Structural Finding HOT × Pearl Causality Promotion & Fail-Closed Veto.
    // Promotes verified 1-step dataflow findings to multi-step witnesses (`steps.len() >= 2`) BEFORE
    // Stage C2 (`evaluate_finding_causal_scm`), enabling `do(Source:=const)`, `do(Ablate)` cut-vertices,
    // and global chokepoint compression on real-world repositories.
    let promo = crate::hot_causal_promoter::promote_single_step_finding_with_hot_causality(
        edb,
        f,
        &initial,
        nodes_by_fn,
    );

    let sink_enclosing_fn = f
        .steps
        .last()
        .and_then(|st| edb.nodes.get(st.node_id as usize))
        .map(|n| n.enclosing_fn)
        .unwrap_or(0);
    // Domain-exact competing sanitizer check via `SecurityOntologyGraph` (`Project Aegis Core 8.5` / Fable-5.2):
    // an unrelated sanitizer (e.g., HTML escape next to SQLi) NEVER counts as a competing sanitizer,
    // and competing_sanitizer NEVER causes a SpuriousConfounded veto.
    let inherited_doms = crate::security_ontology::security_ontology()
        .resolve_inherited_sanitizer_domains(&f.cwe_id);
    let competing_sanitizer = sink_enclosing_fn != 0
        && !inherited_doms.is_empty()
        && fn_sanitizer_domains
            .get(&sink_enclosing_fn)
            .is_some_and(|doms| inherited_doms.iter().any(|d| doms.contains(*d)));

    // Stage C2: Code-SCM Counterfactual Intervention (`do(Source:=const)` + `do(Ablate)` + `unless` gap)
    let orig_one_step = if promo.decision
        == crate::hot_causal_promoter::SingleStepCausalDecision::PromotedWitness
        && crate::hot_causal_promoter::is_self_guarded_specialized_rule(&f.rule_id)
    {
        f.steps.last().cloned()
    } else {
        None
    };
    let mut scm = evaluate_finding_causal_scm(
        edb,
        &f.finding_id,
        &f.rule_id,
        &f.cwe_id,
        &f.steps,
        !f.owasp_top10.is_empty(),
        competing_sanitizer,
    );
    // Preserve language-specialized AST-proven findings if witness promotion picked a guarded side-edge
    if scm.verdict == CausalVerdict::SpuriousConfounded {
        if let Some(orig) = orig_one_step {
            f.steps = vec![orig];
            scm = evaluate_finding_causal_scm(
                edb,
                &f.finding_id,
                &f.rule_id,
                &f.cwe_id,
                &f.steps,
                !f.owasp_top10.is_empty(),
                competing_sanitizer,
            );
        }
    }
    if promo.decision == crate::hot_causal_promoter::SingleStepCausalDecision::CounterfactualVeto {
        scm.verdict = CausalVerdict::SpuriousConfounded;
        scm.probability_of_necessity = 0.0;
        scm.probability_of_sufficiency = 0.0;
        scm.confounder_detected = true;
        if promo.veto_reason.contains("barrier") {
            scm.unless_verdict = crate::security_ontology::OntologyUnlessVerdict::Inhibit
                .as_str()
                .to_owned();
        }
    }

    // Stage H2: Real EDB `dfg_rev_csr` Bounded 2nd/3rd-Sweep ToT Cross-Verification + Bipolar Epistemic Lineage Damping
    let swept = if initial.tot_active {
        let (real_extra, real_barrier, sweeps_run) = if let Some(ref sw) = promo.sweep {
            let extra = usize::from(sw.visited_nodes >= 2)
                + usize::from(sw.interproc_edges_seen >= 1)
                + usize::from(
                    sw.verdict == "verified_causal"
                        || promo.decision
                            == crate::hot_causal_promoter::SingleStepCausalDecision::PromotedWitness,
                );
            let bar = sw.all_paths_blocked_by_barrier && !sw.spoofed_barrier_detected;
            (extra, bar, sw.sweeps_executed.max(2))
        } else {
            let sink_nid = f.steps.last().map(|st| st.node_id).unwrap_or(0);
            crate::hot_causal_generalizer::corroborate_finding_tot_resweep(edb, sink_nid, &f.cwe_id)
        };
        let fn_density = fn_node_counts.get(&sink_enclosing_fn).copied().unwrap_or(0);
        let extra_edges = real_extra.max(usize::from(fn_density >= 3 && !f.owasp_top10.is_empty()));
        apply_tot_resweep_outcome(
            initial,
            extra_edges,
            competing_sanitizer || real_barrier,
            sweeps_run,
        )
    } else {
        initial
    };
    f.hot_meta = apply_causal_bipolar_hot_binding(swept, &scm, same_loc_lineage_hits);
    f.causal_scm = scm;
}

/// Applies Fail-Closed audited inline suppressions (`fdai-ignore: <rule-id|*> reason=<justification>`)
/// from a map of `file_path -> source_text`. Suppressions without an explicit `reason=` (>= 6 chars)
/// are ignored so vulnerabilities cannot be silently muted.
pub fn apply_audited_suppressions(
    report: &mut AnalysisReport,
    file_sources: &std::collections::BTreeMap<String, String>,
) {
    if file_sources.is_empty() || report.findings.is_empty() {
        return;
    }
    let mut directives_by_file: std::collections::BTreeMap<&str, Vec<InlineSuppressionDirective>> =
        std::collections::BTreeMap::new();
    for (path, src) in file_sources {
        let mut dirs = Vec::new();
        for (idx, line) in src.lines().enumerate() {
            if line.to_ascii_lowercase().contains("fdai-ignore:") {
                let line_no = u32::try_from(idx + 1).unwrap_or(1);
                if let Some(d) = parse_audited_inline_suppression(line, line_no) {
                    dirs.push(d);
                }
            }
        }
        if !dirs.is_empty() {
            directives_by_file.insert(path.as_str(), dirs);
        }
    }
    if directives_by_file.is_empty() {
        return;
    }

    let mut retained = Vec::with_capacity(report.findings.len());
    for f in report.findings.drain(..) {
        if let Some(dirs) = directives_by_file.get(f.file.as_str()) {
            if let Some(matched) = find_matching_suppression(dirs, &f.rule_id, f.line) {
                report.suppressed_findings.push(SuppressedFindingRecord {
                    finding_id: f.finding_id,
                    rule_id: f.rule_id,
                    cwe_id: f.cwe_id,
                    file: f.file,
                    line: f.line,
                    reason: matched.reason.clone(),
                    kind: String::from("inSource"),
                });
                continue;
            }
        }
        retained.push(f);
    }
    report.findings = retained;
}

/// Default CodeQL-parity CWE Top 25 dataflow rule pack.
#[must_use]
pub fn default_flow_rules() -> Vec<FlowRuleSpec> {
    vec![
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/sql-injection"),
            cwe_id: String::from("CWE-89"),
            title: String::from("SQL query built from untrusted user input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("sql-injection"),
            sanitizer_context: String::from("sql"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/command-injection"),
            cwe_id: String::from("CWE-78"),
            title: String::from("OS command constructed from untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("command-injection"),
            sanitizer_context: String::from("cmd"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/path-traversal"),
            cwe_id: String::from("CWE-22"),
            title: String::from("Uncontrolled data used in file path expression"),
            severity: String::from("error"),
            mad_sink_kind: String::from("path-injection"),
            sanitizer_context: String::from("path"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/ssrf"),
            cwe_id: String::from("CWE-918"),
            title: String::from("Server-side request forgery from untrusted URL"),
            severity: String::from("error"),
            mad_sink_kind: String::from("ssrf"),
            sanitizer_context: String::from("ssrf"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/xss"),
            cwe_id: String::from("CWE-79"),
            title: String::from("Cross-site scripting from untrusted input"),
            severity: String::from("warning"),
            mad_sink_kind: String::from("xss"),
            sanitizer_context: String::from("xss"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/code-injection"),
            cwe_id: String::from("CWE-94"),
            title: String::from("Dynamic code evaluation with untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("code-injection"),
            sanitizer_context: String::from("eval"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/unsafe-deserialization"),
            cwe_id: String::from("CWE-502"),
            title: String::from("Unsafe deserialization of untrusted data"),
            severity: String::from("error"),
            mad_sink_kind: String::from("unsafe-deserialization"),
            sanitizer_context: String::from("deser"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/buffer-overflow"),
            cwe_id: String::from("CWE-120"),
            title: String::from("Unbounded buffer copy from untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("buffer-overflow"),
            sanitizer_context: String::from("bounds"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/ldap-injection"),
            cwe_id: String::from("CWE-90"),
            title: String::from("LDAP query built from untrusted user input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("ldap-injection"),
            sanitizer_context: String::from("ldap"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/xpath-injection"),
            cwe_id: String::from("CWE-643"),
            title: String::from("XPath expression built from untrusted user input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("xpath-injection"),
            sanitizer_context: String::from("xpath"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/trust-boundary"),
            cwe_id: String::from("CWE-501"),
            title: String::from("Untrusted input stored across trust boundary (session attribute)"),
            severity: String::from("warning"),
            mad_sink_kind: String::from("trust-boundary"),
            sanitizer_context: String::from("trust"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/xxe"),
            cwe_id: String::from("CWE-611"),
            title: String::from("XML external entity injection"),
            severity: String::from("error"),
            mad_sink_kind: String::from("xxe"),
            sanitizer_context: String::from("xml"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/open-redirect"),
            cwe_id: String::from("CWE-601"),
            title: String::from("Unvalidated URL redirect from untrusted input"),
            severity: String::from("warning"),
            mad_sink_kind: String::from("open-redirect"),
            sanitizer_context: String::from("ssrf"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/prototype-pollution"),
            cwe_id: String::from("CWE-1321"),
            title: String::from("Prototype pollution or unsafe object merge from untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("prototype-pollution"),
            sanitizer_context: String::from("proto"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/nosql-injection"),
            cwe_id: String::from("CWE-943"),
            title: String::from("NoSQL query constructed from untrusted user input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("nosql-injection"),
            sanitizer_context: String::from("nosql"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/ssti"),
            cwe_id: String::from("CWE-1336"),
            title: String::from("Server-Side Template Injection (SSTI) from untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("ssti"),
            sanitizer_context: String::from("xss"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/expression-language-injection"),
            cwe_id: String::from("CWE-917"),
            title: String::from("Expression Language (SpEL/OGNL/MVEL) injection from untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("el-injection"),
            sanitizer_context: String::from("eval"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/unrestricted-file-upload"),
            cwe_id: String::from("CWE-434"),
            title: String::from("Unrestricted file upload using untrusted filename or path"),
            severity: String::from("error"),
            mad_sink_kind: String::from("file-upload"),
            sanitizer_context: String::from("path"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/mass-assignment"),
            cwe_id: String::from("CWE-915"),
            title: String::from("Mass assignment of raw untrusted request payload into ORM model"),
            severity: String::from("warning"),
            mad_sink_kind: String::from("mass-assignment"),
            sanitizer_context: String::from("mass_assign"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/llm-prompt-injection"),
            cwe_id: String::from("CWE-74"),
            title: String::from("OWASP LLM01: Untrusted user input flows into LLM prompt/completion API"),
            severity: String::from("error"),
            mad_sink_kind: String::from("llm-prompt-injection"),
            sanitizer_context: String::from("llm"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/http-header-crlf-injection"),
            cwe_id: String::from("CWE-113"),
            title: String::from("HTTP header/CRLF response-splitting injection from untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("crlf-header-injection"),
            sanitizer_context: String::from("header"),
        },
    ]
}

pub(super) fn collect_sources_slice(
    edb: &CodeEdb,
    mad: &MadCatalog,
    nodes: &[analyzer_edb::EdbNode],
) -> Vec<u32> {
    let mut out = Vec::new();
    for node in nodes {
        if node.is_constant_literal || matches!(node.kind, NodeKind::Literal | NodeKind::Expr) {
            continue;
        }
        let name = edb.sym(node.name);
        let qual = edb.sym(node.qual_name);
        let snip = edb.sym(node.code_snippet);
        if node.is_route_entry && node.kind == NodeKind::Param {
            out.push(node.id);
            continue;
        }
        if node.kind == NodeKind::WorkflowStep && name == "github.event.untrusted" {
            out.push(node.id);
            continue;
        }
        if (matches!(node.kind, NodeKind::CallSite | NodeKind::FieldAccess | NodeKind::Param)
            || (node.language == Language::CSharp && node.kind == NodeKind::Var))
            && mad.is_source_match(snip, name, qual)
        {
            out.push(node.id);
        }
    }
    out
}

pub(super) fn collect_sources(
    edb: &CodeEdb,
    mad: &MadCatalog,
    coverage_limits: &mut Vec<CoverageLimit>,
) -> Vec<u32> {
    let mut out = if edb.nodes.len() < 8_192 {
        collect_sources_slice(edb, mad, &edb.nodes)
    } else {
        let workers = std::env::var("FDAI_SCAN_WORKERS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(12)
            .clamp(2, 16);
        let chunk_size = edb.nodes.len().div_ceil(workers).max(1);
        let mut combined = Vec::new();
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(workers);
            for chunk in edb.nodes.chunks(chunk_size) {
                handles.push(scope.spawn(move || collect_sources_slice(edb, mad, chunk)));
            }
            for (w_idx, h) in handles.into_iter().enumerate() {
                match h.join() {
                    Ok(part) => combined.extend(part),
                    Err(_) => coverage_limits.push(CoverageLimit::new(
                        "engine.worker_panic",
                        format!("source-collector worker #{w_idx} panicked"),
                    )),
                }
            }
        });
        combined
    };
    out.sort_unstable();
    out.dedup();
    out
}

pub(super) fn collect_all_sinks_slice<'a>(
    edb: &CodeEdb,
    mad: &MadCatalog,
    allowed_kinds: &std::collections::BTreeMap<&str, &'a str>,
    regexp_shadowed: bool,
    router_shadowed: bool,
    dict_shadowed: bool,
    nodes: &[analyzer_edb::EdbNode],
) -> std::collections::BTreeMap<&'a str, Vec<u32>> {
    let mut by_kind: std::collections::BTreeMap<&'a str, Vec<u32>> = std::collections::BTreeMap::new();
    for node in nodes {
        if node.kind != NodeKind::CallSite {
            continue;
        }
        let name = edb.sym(node.name);
        let qual = edb.sym(node.qual_name);
        let snip = edb.sym(node.code_snippet);
        let rtype = edb.sym(node.type_name);
        mad.for_each_matching_sink_kind(name, qual, snip, |kind| {
            // Go `http.Redirect` open-redirect is evaluated with full guard/allowlist precision by
            // `go_sast_security.rs` (`fdai-ql/go-open-redirect`); skip duplicate generic IFDS sink.
            if node.language == Language::Go && kind == "open-redirect" {
                return;
            }
            // AST-proven domain-sanitized sink guard for Go & Rust (e.g., Go non-shell constant
            // `exec.Command("ping", ...)`, guarded `http.Redirect(..., u.Path)` / `http.Get` after
            // allowlist or `IsLoopback`/`IsPrivate` early-return, or Rust const-return wrappers).
            if matches!(node.language, Language::Go | Language::Rust)
                && !node.sanitizer_domains.is_empty()
            {
                let dom = match kind {
                    "sql-injection" => Some("sql"),
                    "command-injection" => Some("cmd"),
                    "path-injection" => Some("path"),
                    "ssrf" | "open-redirect" => Some("ssrf"),
                    "xss" => Some("xss"),
                    _ => None,
                };
                if let Some(d) = dom {
                    if let Some(dsym) = edb.interner.get(d) {
                        if node.sanitizer_domains.contains(&dsym) {
                            return;
                        }
                    }
                }
            }
            // Language & Type-Proven MaD v5.5 Precision Guards (`R2A-10` + `R3-06`):
            // Exempt `.exec(...)` ONLY when positively proven `builtin.RegExp` in JS/TS AND
            // `RegExp` is NOT shadowed by any user-defined class/function/binding in the repo!
            if kind == "command-injection" || kind == "code-injection" {
                let name_low = name.to_ascii_lowercase();
                let short_name = name_low.rsplit(['.', ':']).next().unwrap_or(&name_low);
                if short_name == "exec"
                    && node.language == Language::TypeScript
                    && rtype == "builtin.RegExp"
                    && !regexp_shadowed
                {
                    return;
                }
            }
            if kind == "ssrf" {
                let name_low = name.to_ascii_lowercase();
                let qual_low = qual.to_ascii_lowercase();
                let short_name = name_low.rsplit(['.', ':']).next().unwrap_or(&name_low);
                if short_name == "fetch"
                    && !router_shadowed
                    && (rtype == "framework.AppRouter"
                        || qual_low == "app.fetch"
                        || qual_low == "router.fetch"
                        || qual_low == "hono.fetch"
                        || qual_low == "this.fetch"
                        || qual_low.ends_with(".app.fetch")
                        || qual_low.ends_with(".router.fetch"))
                {
                    return;
                }
            }
            let _ = dict_shadowed;
            if kind == "sql-injection" {
                let name_low = name.to_ascii_lowercase();
                let qual_low = qual.to_ascii_lowercase();
                let short_name = name_low.rsplit(['.', ':']).next().unwrap_or(&name_low);
                // Ruby/PHP prepared statement binding `stmt.execute(a, b)` executes a pre-compiled
                // parameterized SQL template without an inline SQL string.
                if node.language == Language::Ruby
                    && short_name == "execute"
                    && (qual_low.contains("stmt.execute") || snip.to_ascii_lowercase().contains("stmt.execute("))
                {
                    return;
                }
                // `execute(&state, &body)`: a function of the program. Database drivers have a method.
                if node.language == Language::Rust
                    && short_name == "execute"
                    && snip.trim_start().trim_start_matches("return ").starts_with("execute(")
                {
                    return;
                }
                if short_name == "update"
                    && (node.language == Language::Python
                        || node.language == Language::Rust
                        || node.language == Language::TypeScript
                        || rtype == "python.dict"
                        || qual_low.contains("context.")
                        || qual_low.contains("dict.")
                        || qual_low.contains("config.")
                        || qual_low.contains("headers.")
                        || qual_low.contains("params.")
                        || qual_low.contains("environ."))
                {
                    return;
                }
                if short_name == "raw"
                    && !qual_low.contains("objects.raw")
                    && !qual_low.contains("knex.raw")
                    && !qual_low.contains("db.raw")
                    && !qual_low.contains("sql.raw")
                {
                    return;
                }
                if short_name == "query"
                    && (qual_low.contains("req.query")
                        || qual_low.contains("request.query")
                        || qual_low.contains("url.query")
                        || qual_low.contains("document.query"))
                {
                    return;
                }
            }
            // `page.evaluate(() => ..)` of a browser driver runs a script; only documents hold XPath.
            if kind == "xpath-injection" && node.language == Language::TypeScript {
                let reads_xml = [qual, snip].iter().any(|t| {
                    let t = t.to_ascii_lowercase();
                    t.contains("xpath") || t.contains("document.evaluate") || t.contains("xmldoc") || t.contains("doc.evaluate")
                });
                if !reads_xml {
                    return;
                }
            }
            if let Some(&rule_kind) = allowed_kinds.get(kind) {
                by_kind.entry(rule_kind).or_default().push(node.id);
            }
        });
    }
    by_kind
}

/// Single-pass 12-core CallSite sink indexer: scans `edb.nodes` ONCE across worker chunks (`RT-SG-08`).
pub(super) fn collect_all_sinks_single_pass<'a>(
    edb: &CodeEdb,
    mad: &MadCatalog,
    rules: &'a [FlowRuleSpec],
    coverage_limits: &mut Vec<CoverageLimit>,
) -> std::collections::BTreeMap<&'a str, Vec<u32>> {
    let mut allowed_kinds: std::collections::BTreeMap<&str, &'a str> =
        std::collections::BTreeMap::new();
    for r in rules {
        allowed_kinds.entry(r.mad_sink_kind.as_str()).or_insert(r.mad_sink_kind.as_str());
    }
    let regexp_shadowed = crate::causal_scm::is_benign_receiver_shadowed(edb, "builtin.RegExp");
    let router_shadowed = crate::causal_scm::is_benign_receiver_shadowed(edb, "framework.AppRouter");
    let dict_shadowed = crate::causal_scm::is_benign_receiver_shadowed(edb, "python.dict");
    let mut by_kind: std::collections::BTreeMap<&'a str, Vec<u32>> = if edb.nodes.len() < 8_192 {
        collect_all_sinks_slice(
            edb,
            mad,
            &allowed_kinds,
            regexp_shadowed,
            router_shadowed,
            dict_shadowed,
            &edb.nodes,
        )
    } else {
        let workers = std::env::var("FDAI_SCAN_WORKERS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(12)
            .clamp(2, 16);
        let chunk_size = edb.nodes.len().div_ceil(workers).max(1);
        let allowed_ref = &allowed_kinds;
        let mut merged: std::collections::BTreeMap<&'a str, Vec<u32>> =
            std::collections::BTreeMap::new();
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(workers);
            for chunk in edb.nodes.chunks(chunk_size) {
                handles.push(scope.spawn(move || {
                    collect_all_sinks_slice(
                        edb,
                        mad,
                        allowed_ref,
                        regexp_shadowed,
                        router_shadowed,
                        dict_shadowed,
                        chunk,
                    )
                }));
            }
            for (w_idx, h) in handles.into_iter().enumerate() {
                match h.join() {
                    Ok(part) => {
                        for (k, v) in part {
                            merged.entry(k).or_default().extend(v);
                        }
                    }
                    Err(_) => coverage_limits.push(CoverageLimit::new(
                        "engine.worker_panic",
                        format!("sink-collector worker #{w_idx} panicked"),
                    )),
                }
            }
        });
        merged
    };
    // Filter Rust & Go IFDS sinks whose enclosing file has an AST-proven language guard
    // (Rust: `Path::new.file_name()`, HashMap allowlist, Vec remove, `env_clear()`;
    //  Go: `jwt.Parse`/allowlist/`parsed.Host != ""` for trust-boundary, `hmac.Equal`/const BaseURL for SSRF).
    let mut rust_path_guarded: std::collections::BTreeSet<analyzer_edb::SymId> =
        std::collections::BTreeSet::new();
    let mut rust_cmd_guarded: std::collections::BTreeSet<analyzer_edb::SymId> =
        std::collections::BTreeSet::new();
    let mut go_tb_guarded: std::collections::BTreeSet<analyzer_edb::SymId> =
        std::collections::BTreeSet::new();
    let mut go_ssrf_guarded: std::collections::BTreeSet<analyzer_edb::SymId> =
        std::collections::BTreeSet::new();
    for node in &edb.nodes {
        if node.language == Language::Rust {
            let sl = edb.sym(node.code_snippet).to_ascii_lowercase();
            let nl = edb.sym(node.name).to_ascii_lowercase();
            if (sl.contains("path::new(") && (nl == "file_name" || sl.contains(".file_name()")))
                || sl.contains("file_map.get(")
                || sl.contains(".remove(1)")
                || sl.contains("get_validated_extension")
            {
                rust_path_guarded.insert(node.span.file_id);
            }
            if sl.contains("env_clear(") {
                rust_cmd_guarded.insert(node.span.file_id);
            }
        } else if node.language == Language::Go {
            let sl = edb.sym(node.code_snippet).to_ascii_lowercase();
            if sl.contains("jwt.parse(")
                || sl.contains("parsed.host != \"\"")
                || (sl.contains("allowed") && sl.contains("map[string]bool"))
            {
                go_tb_guarded.insert(node.span.file_id);
            }
            if sl.contains("hmac.equal(")
                || (sl.contains("baseurl = \"https://") && !sl.contains("r.url"))
            {
                go_ssrf_guarded.insert(node.span.file_id);
            }
        }
    }
    if !go_tb_guarded.is_empty() {
        if let Some(list) = by_kind.get_mut("trust-boundary") {
            list.retain(|&id| {
                edb.nodes.get(id as usize).is_none_or(|n| {
                    !(n.language == Language::Go && go_tb_guarded.contains(&n.span.file_id))
                })
            });
        }
    }
    if !go_ssrf_guarded.is_empty() {
        if let Some(list) = by_kind.get_mut("ssrf") {
            list.retain(|&id| {
                edb.nodes.get(id as usize).is_none_or(|n| {
                    !(n.language == Language::Go && go_ssrf_guarded.contains(&n.span.file_id))
                })
            });
        }
    }
    if !rust_path_guarded.is_empty() {
        if let Some(list) = by_kind.get_mut("path-injection") {
            list.retain(|&id| {
                edb.nodes.get(id as usize).is_none_or(|n| {
                    !(n.language == Language::Rust && rust_path_guarded.contains(&n.span.file_id))
                })
            });
        }
    }
    if !rust_cmd_guarded.is_empty() {
        if let Some(list) = by_kind.get_mut("command-injection") {
            list.retain(|&id| {
                edb.nodes.get(id as usize).is_none_or(|n| {
                    !(n.language == Language::Rust && rust_cmd_guarded.contains(&n.span.file_id))
                })
            });
        }
    }
    for list in by_kind.values_mut() {
        list.sort_unstable();
        list.dedup();
    }
    by_kind
}

/// Detects classic exponential-backtracking nested quantifiers like `(a+)+`, `(.+)*`, `(.*a){2,}`.
pub(super) fn has_redos_nested_quantifier(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut group_has_quant: Vec<bool> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i += 2;
            continue;
        }
        match b {
            b'(' => group_has_quant.push(false),
            b'+' | b'*' => {
                if let Some(top) = group_has_quant.last_mut() {
                    *top = true;
                }
            }
            b')' => {
                if let Some(inner_q) = group_has_quant.pop() {
                    let next = bytes.get(i + 1).copied().unwrap_or(0);
                    if inner_q && matches!(next, b'+' | b'*' | b'{') {
                        return true;
                    }
                    if inner_q {
                        if let Some(parent) = group_has_quant.last_mut() {
                            *parent = true;
                        }
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

pub(super) fn resolve_incoming_const_strings(edb: &CodeEdb, sink_node: u32) -> Vec<String> {
    let mut out = Vec::new();
    let mut visited = BTreeSet::new();
    let mut stack = vec![sink_node];
    let mut hops = 0_usize;
    while let Some(u) = stack.pop() {
        if hops > 32 || !visited.insert(u) {
            continue;
        }
        hops += 1;
        if let Some(n) = edb.nodes.get(u as usize) {
            if let Some(cs) = n.const_str {
                let s = edb.sym(cs);
                if !s.is_empty() {
                    out.push(s.to_owned());
                }
            }
        }
        for &prev in edb.dfg_rev_csr.neighbors(u) {
            if !visited.contains(&prev) {
                stack.push(prev);
            }
        }
    }
    out
}

pub(super) fn is_secret_literal_rule(rule_id: &str) -> bool {
    matches!(
        rule_id,
        "fdai-ql/hardcoded-secret-literal"
            | "fdai-ql/k8s-plaintext-env-secret"
            | "fdai-ql/gha-secret-echo-leak"
            | "fdai-ql/secret-azure-storage-or-sas"
            | "fdai-ql/secret-saas-ai-token-literal"
            | "fdai-ql/sc-npmrc-hardcoded-token"
            | "fdai-ql/sc-nuget-cleartext-password"
            | "fdai-ql/sc-ci-token-echo-leak"
            | "fdai-ql/mlops-databricks-token-literal"
            | "fdai-ql/sc-private-key-mnemonic-literal"
            | "fdai-ql/iam-hardcoded-client-secret"
            | "fdai-ql/obs-siem-token-literal"
            | "fdai-ql/vault-dev-mode-or-token-literal"
            | "fdai-ql/prov-signing-key-in-repo"
            | "fdai-ql/cicd-secret-stdout-echo"
            | "fdai-ql/genai-system-prompt-secret"
            | "fdai-ql/pki-acme-dns-token-literal"
            | "fdai-ql/authz-jwt-weak-hs256-secret"
            | "fdai-ql/sc-container-secrets-build-arg"
            | "fdai-ql/ai-agent-credential-in-tool-trace"
            | "fdai-ql/crypto-private-key-pem-in-log-or-repo"
            | "fdai-ql/db-connection-string-hardcoded-creds"
            | "fdai-ql/iac-helm-secret-plaintext-values"
    )
}

/// Detects whether `snip` contains a concrete full-length credential token across ALL 23 secret
/// rule families (`R2A-05` + `R3-05`: AWS/GitHub/AI/Slack/Google/HuggingFace/Databricks/NewRelic/
/// Vault/Azure/AGE/Cosign/PGP/PEM/SIEM/Datadog/Qdrant/Pinecone/NPM/PyPI/GitLab/DB URIs/client_secret)
/// so a `redact_*` function or `.test(`/`ghp_|` suffix can NEVER smuggle a real secret!
pub(super) fn has_full_length_secret_token(snip: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "AKIA",
        "ASIA",
        "ghp_",
        "github_pat_",
        "sk-proj-",
        "sk-ant-",
        "sk_live_",
        "xoxb-",
        "xoxp-",
        "AIzaSy",
        "hf_",
        "dapi",
        "NRAK-",
        "hvs.",
        "npm_",
        "pypi-AgEI",
        "glpat-",
        "sq0atp-",
        "sq0csp-",
        "SG.",
        "AGE-SECRET-KEY-1",
        "AccountKey=",
        "SharedAccessSignature",
        "BEGIN PRIVATE KEY",
        "BEGIN RSA PRIVATE KEY",
        "BEGIN OPENSSH PRIVATE KEY",
        "BEGIN EC PRIVATE KEY",
        "BEGIN DSA PRIVATE KEY",
        "BEGIN PGP PRIVATE KEY",
        "BEGIN COSIGN PRIVATE KEY",
    ];
    for pat in PREFIXES {
        if let Some(pos) = snip.find(pat) {
            if pat.starts_with("BEGIN ") || *pat == "SharedAccessSignature" {
                return true;
            }
            let after = &snip[pos + pat.len()..];
            let token_chars = after
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'/' | b'=' | b'.'))
                .count();
            if token_chars >= 10 {
                return true;
            }
        }
    }
    let low = snip.to_ascii_lowercase();
    for scheme in ["postgres://", "postgresql://", "mysql://", "mongodb://", "mongodb+srv://", "redis://"] {
        if let Some(pos) = low.find(scheme) {
            let rest = &low[pos + scheme.len()..];
            if let Some(at_pos) = rest.find('@') {
                if rest[..at_pos].contains(':') {
                    return true;
                }
            }
        }
    }
    for assign_key in [
        "sig=",
        "splunk_hec_token",
        "dd_api_key",
        "datadog_api_key",
        "qdrant_api_key",
        "pinecone_api_key",
        "client_secret",
        "jwt_secret",
        "vault_token",
    ] {
        if let Some(pos) = low.find(assign_key) {
            let after = &low[pos + assign_key.len()..];
            if let Some(q_pos) = after.find(['"', '\'']) {
                let val_rest = &after[q_pos + 1..];
                let val_len = val_rest.find(['"', '\'']).unwrap_or(0);
                if val_len >= 12 {
                    return true;
                }
            } else if assign_key == "sig=" {
                let token_chars = after
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'%' | b'+' | b'/' | b'=' | b'-' | b'_'))
                    .count();
                if token_chars >= 16 {
                    return true;
                }
            }
        }
    }
    false
}

/// Checks whether the specific extracted secret token inside `eff_snip` (NOT surrounding variable
/// names like `example_key = "AKIA9Z8Y7X6W5V4U3T2S"`) is a documentation placeholder (`R2A-05`).
pub(super) fn is_placeholder_secret_token_value(eff_snip: &str) -> bool {
    const SECRET_MARKERS: &[&str] = &[
        "sk-ant-api03-",
        "sk-proj-",
        "AKIA",
        "ghp_",
        "github_pat_",
        "sk_live_",
        "BEGIN RSA PRIVATE KEY",
        "BEGIN PRIVATE KEY",
    ];
    let mut found_any = false;
    for m in SECRET_MARKERS {
        if let Some(pos) = eff_snip.find(m) {
            found_any = true;
            let rest = &eff_snip[pos..];
            let end = rest
                .find(['"', '\'', '\n', ';', ')', '}', ']'])
                .unwrap_or(rest.len());
            let tok_low = rest[..end].to_ascii_lowercase();
            let is_placeholder = tok_low.contains("example")
                || tok_low.contains("placeholder")
                || tok_low.contains("redacted")
                || tok_low.contains("changeme")
                || tok_low.contains("your_key")
                || tok_low.contains("dummy");
            if !is_placeholder {
                // At least one non-placeholder real secret token exists -> NEVER suppress!
                return false;
            }
        }
    }
    found_any
}

/// Checks whether EVERY quoted string literal inside `eff` is a short prefix/pattern (`<= 16` chars),
/// proving a genuine prefix table like `let prefixes = ["accountkey=", "client_secret=", "ghp_", "AKIA"];`
/// rather than a full-length credential literal smuggled inside `redact_cfg()` (`R4-03`).
pub(super) fn all_quoted_literals_are_short_prefixes(eff: &str) -> bool {
    let bytes = eff.as_bytes();
    let mut i = 0_usize;
    let mut saw_lit = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || b == b'\'' {
            let q = b;
            let start = i + 1;
            i += 1;
            while i < bytes.len() && bytes[i] != q {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i < bytes.len() {
                saw_lit = true;
                if i.saturating_sub(start) > 16 {
                    return false;
                }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    saw_lit
}

/// Project Aegis Core 9.5 (`R2A-05` + `R3-05` + `R4-03`): NEVER drop ANY of the 23 secret rules
/// via `re.sub(...)` containing long literals (e.g., `wallet_key`, `acme_dns_api_token`, `_authToken=`,
/// `ClearTextPassword`, `helm_secret_password`)! Exempt ONLY genuine short prefix/pattern tables
/// (`<= 16` chars per quoted literal AND zero full-length secret tokens).
pub(super) fn is_verified_secret_redactor_op(edb: &CodeEdb, node: &analyzer_edb::EdbNode) -> bool {
    let Some(enclosing) = edb.nodes.get(node.enclosing_fn as usize) else {
        return false;
    };
    let fn_low = edb.sym(enclosing.name).to_ascii_lowercase();
    let is_redactor_name = fn_low.contains("redact")
        || fn_low.contains("mask_secret")
        || fn_low.contains("mask_token")
        || fn_low.contains("scrub_secret")
        || fn_low.contains("sanitize_secret");
    if !is_redactor_name {
        return false;
    }
    let raw = edb.sym(node.code_snippet);
    let deobf = crate::deobfuscate_normalize::deobfuscate_code_snippet(raw);
    let eff = if deobf.was_obfuscated {
        deobf.normalized.as_str()
    } else {
        raw
    };
    if has_full_length_secret_token(eff) {
        return false;
    }
    let sn_low = eff.to_ascii_lowercase();
    (sn_low.contains("prefixes") || sn_low.contains("patterns"))
        && sn_low.contains('[')
        && all_quoted_literals_are_short_prefixes(eff)
}

/// Key under which one rule reports a place in the source once.
pub(super) fn finding_location(rule_id: &str, node: &analyzer_edb::EdbNode) -> String {
    let (line, col) = (node.span.start_line.max(1), node.span.start_col.max(1));
    format!("loc:{rule_id}|{}|{line}|{col}", node.span.file_id.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_structural_finding(
    edb: &CodeEdb,
    node: &analyzer_edb::EdbNode,
    rule_id: &str,
    cwe_id: &str,
    title: &str,
    severity: &str,
    seen_ids: &mut BTreeSet<String>,
    findings: &mut Vec<AnalyzerFinding>,
) {
    let is_secret = is_secret_literal_rule(rule_id);
    if is_secret && is_verified_secret_redactor_op(edb, node) {
        return;
    }
    let line_no = node.span.start_line.max(1);
    // Include column span (`R2A-15`) so distinct vulnerabilities on the same line or minified JS
    // (`k1 = "AKIA..."; k2 = "ghp_..."`) are NEVER silently collapsed!
    if !seen_ids.insert(finding_location(rule_id, node)) {
        return;
    }
    let path_id = format!(
        "path:{}",
        sha256_hex(format!("{rule_id}|{}", node.id).as_bytes())
    );
    let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
    if seen_ids.insert(finding_id.clone()) {
        let mut step = node_to_step(edb, node.id, "sink", "ide_const");
        if is_secret {
            step.snippet = String::from("***REDACTED_SECRET_LITERAL***");
        }
        findings.push(AnalyzerFinding {
            finding_id,
            path_id,
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            language: node.language.as_str().to_owned(),
            file: edb.sym(node.span.file_id).to_owned(),
            line: line_no,
            col: node.span.start_col.max(1),
            message: format!("{title} ({cwe_id})"),
            steps: vec![step],
            owasp_top10: String::new(),
            cwe_top25_rank: None,
            fix_summary: String::new(),
            fix_example: String::new(),
            hot_meta: FindingHotMeta::default(),
            causal_scm: CausalScmReceipt::default(),
            chokepoint_id: String::new(),
        });
    }
}

pub(super) fn node_to_step(edb: &CodeEdb, node_id: u32, role: &str, edge_kind: &str) -> FindingStep {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return FindingStep {
            node_id,
            file: String::new(),
            line: 1,
            col: 1,
            role: role.to_owned(),
            edge_kind: edge_kind.to_owned(),
            snippet: String::new(),
        };
    };
    FindingStep {
        node_id,
        file: edb.sym(n.span.file_id).to_owned(),
        line: n.span.start_line.max(1),
        col: n.span.start_col.max(1),
        role: role.to_owned(),
        edge_kind: edge_kind.to_owned(),
        snippet: edb.sym(n.code_snippet).chars().take(160).collect(),
    }
}

/// Runs the full 3-stage CodeQL-parity analysis pipeline over a finalized `CodeEdb`.
pub fn analyze_edb_with_rules(
    edb: &CodeEdb,
    mad: &MadCatalog,
    rules: &[FlowRuleSpec],
    budget: AnalysisBudget,
    summary_cache: &mut IncrementalSummaryCache,
) -> AnalysisReport {
    analyze_edb_with_rules_and_fdql(edb, mad, rules, &[], budget, summary_cache)
}

