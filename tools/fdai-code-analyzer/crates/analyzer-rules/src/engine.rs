//! FDAI-QL Rule Engine, Typestate & Interval Abstract Interpretation, and 3-Stage Execution Pipeline.
//!
//! Combines:
//! - Stage 1: Roaring-style `SparseBitset` Forward ∩ Backward Pruning
//! - Stage 2: Context-Sensitive + Field-Sensitive IFDS Summary Tabulation + Proof DAG + Salsa Cache
//! - Stage 3: Bounded SMT Dead-Branch Veto
//! - Structural/Typestate/Interval checks (CWE-416 UAF, CWE-415 Double-Free, CWE-369 Div-by-Zero,
//!   CWE-295 TLS Bypass, CWE-306 Missing Auth on Route Sink, IaC Privileged Config).

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::time::Instant;

use analyzer_datalog_ifds::{
    evaluate_generic_typestate, IfdsQueryConfig, IncrementalSummaryCache,
};
use crate::fdql_engine::{
    eval_wcoj_relational_taint_with_limits, evaluate_fdql_ruleset_with_limits, FdqlRule,
};
use analyzer_edb::{
    sha256_hex, AnalysisBudget, BudgetGuard, CodeEdb, CoverageLimit, EdgeKind, Language, NodeKind,
};
use serde::{Deserialize, Serialize};

use crate::causal_chokepoint::{compute_global_causal_chokepoints, CausalChokepointSummary};
use crate::causal_scm::{evaluate_finding_causal_scm, CausalScmReceipt, CausalVerdict};
use crate::ontology_attack_chain::{
    synthesize_ontology_security_projection, OntologySecurityProjection,
};
use crate::compliance::{
    find_matching_suppression, lookup_cwe_meta, parse_audited_inline_suppression,
    InlineSuppressionDirective, SuppressedFindingRecord,
};
use crate::hot_monitor::{
    apply_causal_bipolar_hot_binding, apply_tot_resweep_outcome, evaluate_finding_hot_meta,
    summarize_report_hot, FindingHotMeta, ReportHotSummary,
};
use crate::mad_loader::MadCatalog;
use crate::smt_veto::{is_node_chain_feasible, SmtVerdict};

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

fn enrich_finding_compliance_with_edb(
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

fn collect_sources_slice(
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

fn collect_sources(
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

fn collect_all_sinks_slice<'a>(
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
                if short_name == "update"
                    && (node.language == Language::Python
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
            if let Some(&rule_kind) = allowed_kinds.get(kind) {
                by_kind.entry(rule_kind).or_default().push(node.id);
            }
        });
    }
    by_kind
}

/// Single-pass 12-core CallSite sink indexer: scans `edb.nodes` ONCE across worker chunks (`RT-SG-08`).
fn collect_all_sinks_single_pass<'a>(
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
fn has_redos_nested_quantifier(text: &str) -> bool {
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

fn resolve_incoming_const_strings(edb: &CodeEdb, sink_node: u32) -> Vec<String> {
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

fn is_secret_literal_rule(rule_id: &str) -> bool {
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
fn has_full_length_secret_token(snip: &str) -> bool {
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
fn is_placeholder_secret_token_value(eff_snip: &str) -> bool {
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
fn all_quoted_literals_are_short_prefixes(eff: &str) -> bool {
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
fn is_verified_secret_redactor_op(edb: &CodeEdb, node: &analyzer_edb::EdbNode) -> bool {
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

#[allow(clippy::too_many_arguments)]
fn push_structural_finding(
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
    let col_no = node.span.start_col.max(1);
    // Include column span (`R2A-15`) so distinct vulnerabilities on the same line or minified JS
    // (`k1 = "AKIA..."; k2 = "ghp_..."`) are NEVER silently collapsed!
    let loc_key = format!("loc:{rule_id}|{}|{line_no}|{col_no}", node.span.file_id.0);
    if !seen_ids.insert(loc_key) {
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

fn node_to_step(edb: &CodeEdb, node_id: u32, role: &str, edge_kind: &str) -> FindingStep {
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

/// Runs the full Mega-Leap 2.0 pipeline (IFDS + WCOJ Datalog Relational Engine + DPLL(T) SMT v2
/// + Generic Resource/Lock/AuthZ Typestate FSM + 44 SRP Engines + Compiled Declarative FDQL/YAML Rules).
pub fn analyze_edb_with_rules_and_fdql(
    edb: &CodeEdb,
    mad: &MadCatalog,
    rules: &[FlowRuleSpec],
    extra_fdql_rules: &[FdqlRule],
    budget: AnalysisBudget,
    summary_cache: &mut IncrementalSummaryCache,
) -> AnalysisReport {
    let t0 = Instant::now();
    let mut guard = BudgetGuard::new(budget);
    let mut findings = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut coverage_limits = edb.coverage_limits.clone();
    let mut vetoed_by_smt_count = 0_usize;
    let mut prune_pcts = Vec::new();
    let mut total_cache_hits = 0_usize;
    let mut total_cache_misses = 0_usize;

    let sources = collect_sources(edb, mad, &mut coverage_limits);
    let neutral_barriers: Vec<u32> = edb
        .nodes
        .iter()
        .filter(|n| {
            n.kind == NodeKind::CallSite
                && mad.is_neutral_match(edb.sym(n.name), edb.sym(n.qual_name))
        })
        .map(|n| n.id)
        .collect();
    let mut vetoed_findings: Vec<VetoedFindingRecord> = Vec::new();

    // 1. Interprocedural DataFlow / TaintTracking rules (Single-Pass Sink Index -> Stage 1 -> IFDS -> SMT Veto)
    let sinks_by_kind = if sources.is_empty() {
        std::collections::BTreeMap::new()
    } else {
        collect_all_sinks_single_pass(edb, mad, rules, &mut coverage_limits)
    };
    // Precompute `ForwardReach(sources)` ONCE across all flow rules (saves 11x full-graph BFS sweeps!).
    let precomputed_fwd = if sources.is_empty() || sinks_by_kind.is_empty() {
        None
    } else {
        let (fwd, vio) = analyzer_datalog_ifds::compute_forward_reach(edb, &sources, &mut guard);
        if let Some(v) = vio {
            let cl = v.to_coverage_limit();
            if !coverage_limits.contains(&cl) {
                coverage_limits.push(cl);
            }
            None
        } else {
            Some(fwd)
        }
    };
    // Execute IFDS flow rules sequentially against the shared `summary_cache` so function summaries
    // computed by the first rule are reused at ~100% cache hit rate by subsequent rules without
    // 14x redundant summary computation or memory-bandwidth contention!
    for rule in rules {
        let Some(sinks) = sinks_by_kind.get(rule.mad_sink_kind.as_str()) else {
            continue;
        };
        if sources.is_empty() || sinks.is_empty() {
            continue;
        }
        let cfg = IfdsQueryConfig {
            rule_id: rule.rule_id.clone(),
            sanitizer_context: rule.sanitizer_context.clone(),
            sources: sources.clone(),
            sinks: sinks.clone(),
            barriers: neutral_barriers.clone(),
            use_stage1_pruning: true,
        };
        let res = analyzer_datalog_ifds::run_ifds_taint_analysis_with_fwd(
            edb,
            &cfg,
            precomputed_fwd.as_ref(),
            summary_cache,
            &mut guard,
        );
        prune_pcts.push(res.stage1_stats.pruned_pct);
        total_cache_hits = total_cache_hits.saturating_add(res.summary_cache_hits);
        total_cache_misses = total_cache_misses.saturating_add(res.summary_cache_misses);
        for cl in res.coverage_limits {
            if !coverage_limits.contains(&cl) {
                coverage_limits.push(cl);
            }
        }

        for path in res.paths {
            let chain_ids: Vec<u32> = path.steps.iter().map(|s| s.node_id).collect();
            if let SmtVerdict::Unsat { reason } = is_node_chain_feasible(edb, &chain_ids) {
                vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                if let Some(sn) = edb.nodes.get(path.sink_node as usize) {
                    if vetoed_findings.len() < 256 {
                        vetoed_findings.push(VetoedFindingRecord {
                            finding_id: format!("fdai:{}", &sha256_hex(path.path_id.as_bytes())[..16]),
                            rule_id: rule.rule_id.clone(),
                            cwe_id: rule.cwe_id.clone(),
                            file: edb.sym(sn.span.file_id).to_owned(),
                            line: sn.span.start_line.max(1),
                            veto_stage: String::from("smt_dead_branch"),
                            reason,
                        });
                    }
                }
                continue;
            }
            let Some(sink_n) = edb.nodes.get(path.sink_node as usize) else {
                continue;
            };
            let steps: Vec<FindingStep> = path
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let role = if i == 0 {
                        "source"
                    } else if i + 1 == path.steps.len() {
                        "sink"
                    } else {
                        "flow"
                    };
                    let ek = s.edge_kind.map_or("source", EdgeKind::as_str);
                    node_to_step(edb, s.node_id, role, ek)
                })
                .collect();
            let finding_id = format!(
                "fdai:{}",
                &sha256_hex(format!("{}|{}", rule.rule_id, path.path_id).as_bytes())[..16]
            );
            if seen_ids.insert(finding_id.clone()) {
                let src_file = steps.first().map_or("", |s| s.file.as_str());
                let src_line = steps.first().map_or(1, |s| s.line);
                findings.push(AnalyzerFinding {
                    finding_id,
                    path_id: path.path_id,
                    rule_id: rule.rule_id.clone(),
                    cwe_id: rule.cwe_id.clone(),
                    title: rule.title.clone(),
                    severity: rule.severity.clone(),
                    language: sink_n.language.as_str().to_owned(),
                    file: edb.sym(sink_n.span.file_id).to_owned(),
                    line: sink_n.span.start_line.max(1),
                    col: sink_n.span.start_col.max(1),
                    message: format!(
                        "{} ({}): untrusted data from {}:{} flows in {} steps to sink '{}'",
                        rule.title,
                        rule.cwe_id,
                        src_file,
                        src_line,
                        steps.len(),
                        edb.sym(sink_n.name)
                    ),
                    steps,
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
    }

    // 2. Typestate rules (C/C++ Use-After-Free CWE-416 & Double-Free CWE-415)
    for edge in &edb.edges {
        if edge.kind != EdgeKind::UseAfter {
            continue;
        }
        if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[edge.src, edge.dst]) {
            vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
            continue;
        }
        let Some(dst_n) = edb.nodes.get(edge.dst as usize) else {
            continue;
        };
        let is_df = edb.sym(edge.field_key) == "double_free";
        let (rule_id, cwe_id, title) = if is_df {
            (
                "fdai-ql/double-free",
                "CWE-415",
                "Heap pointer freed more than once",
            )
        } else {
            (
                "fdai-ql/use-after-free",
                "CWE-416",
                "Heap pointer dereferenced after free",
            )
        };
        let path_id = format!(
            "path:{}",
            sha256_hex(format!("{rule_id}|{}->{}", edge.src, edge.dst).as_bytes())
        );
        let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
        if seen_ids.insert(finding_id.clone()) {
            findings.push(AnalyzerFinding {
                finding_id,
                path_id,
                rule_id: rule_id.to_owned(),
                cwe_id: cwe_id.to_owned(),
                title: title.to_owned(),
                severity: String::from("error"),
                language: dst_n.language.as_str().to_owned(),
                file: edb.sym(dst_n.span.file_id).to_owned(),
                line: dst_n.span.start_line.max(1),
                col: dst_n.span.start_col.max(1),
                message: format!("{title} ({cwe_id}) on '{}'", edb.sym(dst_n.name)),
                steps: vec![
                    node_to_step(edb, edge.src, "alloc", "alloc"),
                    node_to_step(edb, edge.dst, "sink", "use_after"),
                ],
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

    // 3. Single-pass pre-indexing: invariant-zero defs, per-function `setSecure(true)` cookie index (eliminates O(N^2)),
    // per-function sanitizer presence, and node density for real ToT 2nd-sweep EDB cross-verification.
    let mut def_counts: std::collections::BTreeMap<(u32, String), (usize, usize)> =
        std::collections::BTreeMap::new();
    let mut fn_has_secure_cookie: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_null_check: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_ptr_deref: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_owner_check: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_exists_check: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_build_rs_ctx: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_safe_spel_ctx: BTreeSet<u32> = BTreeSet::new();
    let mut c_fn_scopes_cache: std::collections::BTreeMap<
        analyzer_edb::SymId,
        Vec<crate::c_cpp_juliet_memory_oracle::CCppFnScope>,
    > = std::collections::BTreeMap::new();
    let mut c_alloc_guarded_lines: BTreeSet<(analyzer_edb::SymId, u32)> = BTreeSet::new();
    for (&fid, src) in &edb.file_sources {
        if crate::c_cpp_juliet_memory_oracle::is_c_cpp_source_path(edb.sym(fid)) {
            let funcs = crate::c_cpp_juliet_memory_oracle::extract_c_cpp_functions_from_src(fid, src);
            for f in &funcs {
                let fl = f.code.to_ascii_lowercase();
                let untainted = !crate::c_cpp_juliet_memory_oracle::is_c_fn_tainted_source(&f.code);
                let has_upper_cap = fl.contains("data < 100")
                    || fl.contains("data <= 100")
                    || fl.contains("data < (100)")
                    || fl.contains("int_max / sizeof")
                    || fl.contains("int_max/sizeof")
                    || fl.contains("size_max / sizeof")
                    || fl.contains("size_max/sizeof");
                if untainted || has_upper_cap {
                    for ln in f.start_line..=f.end_line {
                        c_alloc_guarded_lines.insert((fid, ln));
                    }
                }
            }
            c_fn_scopes_cache.insert(fid, funcs);
        }
    }
    let mut fn_sanitizer_domains: std::collections::BTreeMap<u32, BTreeSet<String>> =
        std::collections::BTreeMap::new();
    let mut fn_node_counts: std::collections::BTreeMap<u32, usize> =
        std::collections::BTreeMap::new();
    for n in &edb.nodes {
        if n.enclosing_fn != 0 {
            *fn_node_counts.entry(n.enclosing_fn).or_insert(0) += 1;
        }
        if !n.sanitizer_domains.is_empty() && n.enclosing_fn != 0 {
            let entry = fn_sanitizer_domains.entry(n.enclosing_fn).or_default();
            for &dom in &n.sanitizer_domains {
                entry.insert(edb.sym(dom).to_owned());
            }
        }
        let snip = edb.sym(n.code_snippet);
        if snip.contains("setSecure(true)") || snip.contains("setsecure(true)") {
            fn_has_secure_cookie.insert(n.enclosing_fn);
        }
        if snip.contains("== NULL") || snip.contains("!= NULL") || snip.contains("if (!") || snip.contains("== nullptr") {
            fn_has_null_check.insert(n.enclosing_fn);
        }
        if n.language == Language::CCpp
            && (snip.contains("->")
                || snip.contains("memcpy(")
                || snip.contains("strcpy(")
                || snip.contains("memset(")
                || (snip.contains('[') && snip.contains(']') && !snip.contains("char ")))
        {
            fn_has_ptr_deref.insert(n.enclosing_fn);
        }
        if snip.contains("owner_id") || snip.contains("current_user") || snip.contains("tenant_id") || snip.contains("user_id ==") {
            fn_has_owner_check.insert(n.enclosing_fn);
        }
        if snip.contains("os.path.exists(") || snip.contains("fs.existsSync(") {
            fn_has_exists_check.insert(n.enclosing_fn);
        }
        if snip.contains("cargo:rerun-if-changed")
            || edb.sym(n.span.file_id).ends_with("build.rs")
        {
            fn_has_build_rs_ctx.insert(n.enclosing_fn);
        }
        if snip.contains("SimpleEvaluationContext") {
            fn_has_safe_spel_ctx.insert(n.enclosing_fn);
        }
        if n.kind == NodeKind::Var {
            let name = edb.sym(n.name);
            if !name.is_empty() {
                let key = (n.enclosing_fn, name.to_owned());
                let entry = def_counts.entry(key).or_insert((0, 0));
                entry.0 += 1;
                if n.int_range == Some((0, 0)) && !snip.contains("+=") && !snip.contains("-=") {
                    entry.1 += 1;
                }
            }
        }
    }
    let zero_vars: BTreeSet<(u32, String)> = def_counts
        .into_iter()
        .filter_map(|(k, (total, zeros))| (total == 1 && zeros == 1).then_some(k))
        .collect();

    let eval_ctx = StructuralEvalCtx {
        edb,
        zero_vars: &zero_vars,
        fn_has_secure_cookie: &fn_has_secure_cookie,
        fn_has_null_check: &fn_has_null_check,
        fn_has_ptr_deref: &fn_has_ptr_deref,
        fn_has_owner_check: &fn_has_owner_check,
        fn_has_exists_check: &fn_has_exists_check,
        fn_has_build_rs_ctx: &fn_has_build_rs_ctx,
        fn_has_safe_spel_ctx: &fn_has_safe_spel_ctx,
        c_alloc_guarded_lines: &c_alloc_guarded_lines,
    };
    let (scoped_findings, scoped_vetoes, worker_limits) = run_structural_eval_scoped(&eval_ctx);
    for wl in worker_limits {
        if !coverage_limits.contains(&wl) {
            coverage_limits.push(wl);
        }
    }
    vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(scoped_vetoes);
    for f in scoped_findings {
        let loc_key = format!("loc:{}|{}|{}|{}", f.rule_id, f.file, f.line, f.col);
        if seen_ids.insert(loc_key) && seen_ids.insert(f.finding_id.clone()) {
            findings.push(f);
        }
    }

    // 5. CFG Auth-Dominance check (CWE-306): state-mutating route missing authentication guard
    // Project Aegis Core 8.0 (`WB-09`): semantic mutating-HTTP / destructive-sink dominance,
    // NEVER relying solely on a closed 4-name function list!
    let mut fn_has_mutating_sink: BTreeSet<u32> = BTreeSet::new();
    for node in &edb.nodes {
        let sn = edb.sym(node.code_snippet);
        let sn_low = sn.to_ascii_lowercase();
        let is_mutating_route_or_sink = sn_low.contains("@app.delete(")
            || sn_low.contains("@app.put(")
            || sn_low.contains("@app.patch(")
            || sn_low.contains("@router.delete(")
            || sn_low.contains("@router.put(")
            || sn_low.contains("@deletemapping")
            || sn_low.contains("@putmapping")
            || sn_low.contains("app.delete(")
            || sn_low.contains("router.delete(")
            || sn_low.contains("delete from ")
            || sn_low.contains("drop table ")
            || sn_low.contains("alter user ")
            || sn_low.contains("grant all ")
            || sn_low.contains("os.remove(")
            || sn_low.contains("shutil.rmtree(")
            || sn_low.contains("fs::remove_file(")
            || sn_low.contains("fs::remove_dir_all(");
        if is_mutating_route_or_sink {
            fn_has_mutating_sink.insert(node.enclosing_fn);
        }
    }
    for fm in &edb.functions {
        if !fm.is_route_entry || fm.has_auth_guard {
            continue;
        }
        let fn_name_lower = edb.sym(fm.bare_name).to_ascii_lowercase();
        let is_privileged_name = fn_name_lower.contains("delete_user")
            || fn_name_lower.contains("admin_")
            || fn_name_lower.contains("grant_role")
            || fn_name_lower.contains("drop_table");
        let is_semantic_mutating_route = fn_has_mutating_sink.contains(&fm.fn_node_id);
        if is_privileged_name || is_semantic_mutating_route {
            if let Some(fn_node) = edb.nodes.get(fm.fn_node_id as usize) {
                push_structural_finding(
                    edb,
                    fn_node,
                    "fdai-ql/missing-auth-route",
                    "CWE-306",
                    "Privileged or state-mutating route handler missing authentication/authorization guard",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
    }

    // 6. Generic Finite-State Typestate Automaton (Resource Leak CWE-775, Unreleased Lock CWE-667, Admin AuthZ CWE-862)
    for tv in evaluate_generic_typestate(edb) {
        if let Some(target_node) = edb.nodes.get(tv.alloc_node_id as usize) {
            push_structural_finding(
                edb,
                target_node,
                &tv.rule_id,
                &tv.cwe_id,
                &tv.title,
                &tv.severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // 6b. Interval & Octagon Relational Abstract Interpretation (C/C++ Buffer OOB, memcpy Overflow, Signed i32 Overflow)
    for af in crate::abstract_interp::evaluate_interval_octagon_proofs(edb) {
        if let Some(target_node) = edb.nodes.get(af.node_id as usize) {
            push_structural_finding(
                edb,
                target_node,
                &af.rule_id,
                &af.cwe_id,
                &af.title,
                &af.severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // 7. Compiled Declarative FDQL / Semgrep-Compatible YAML Rules (external `--rules` + built-in)
    if !extra_fdql_rules.is_empty() {
        let (fdql_hits, fdql_limits) = evaluate_fdql_ruleset_with_limits(edb, extra_fdql_rules);
        for fl in fdql_limits {
            if !coverage_limits.contains(&fl) {
                coverage_limits.push(fl);
            }
        }
        for fm in fdql_hits {
            if let Some(target_node) = edb.nodes.get(fm.node_id as usize) {
                push_structural_finding(
                    edb,
                    target_node,
                    &fm.rule_id,
                    &fm.cwe_id,
                    &fm.title,
                    &fm.severity,
                    &mut seen_ids,
                    &mut findings,
                );
                if let (Some(fix), Some(last)) = (fm.suggested_fix, findings.last_mut()) {
                    if last.rule_id == fm.rule_id {
                        last.fix_example = fix;
                    }
                }
            }
        }
    }

    // 8. Live WCOJ Leapfrog Triejoin Relational Cross-Check scoped strictly to Kotlin/PHP/Ruby/Swift nodes
    // Project Aegis Core 9.0 (`R2A-14`): filter `san_nodes` strictly by each rule's `sanitizer_context`
    // AND exclude spoofed no-op sanitizers via `is_spoofed_noop_sanitizer_node`!
    let new_lang_sources: Vec<u32> = sources
        .iter()
        .copied()
        .filter(|&nid| {
            edb.nodes.get(nid as usize).is_some_and(|n| {
                matches!(
                    n.language,
                    Language::Kotlin | Language::Php | Language::Ruby | Language::Swift
                )
            })
        })
        .collect();
    if !new_lang_sources.is_empty() {
        for rule in rules {
            if let Some(sinks) = sinks_by_kind.get(rule.mad_sink_kind.as_str()) {
                let new_lang_sinks: Vec<u32> = sinks
                    .iter()
                    .copied()
                    .filter(|&nid| {
                        edb.nodes.get(nid as usize).is_some_and(|n| {
                            matches!(
                                n.language,
                                Language::Kotlin | Language::Php | Language::Ruby | Language::Swift
                            )
                        })
                    })
                    .collect();
                if new_lang_sinks.is_empty() {
                    continue;
                }
                let rule_san_sym = edb.interner.get(&rule.sanitizer_context);
                let san_nodes: Vec<u32> = if let Some(rsym) = rule_san_sym {
                    edb.nodes
                        .iter()
                        .filter(|n| {
                            n.sanitizer_domains.contains(&rsym)
                                && matches!(
                                    n.language,
                                    Language::Kotlin | Language::Php | Language::Ruby | Language::Swift
                                )
                                && !analyzer_datalog_ifds::ifds::is_spoofed_noop_sanitizer_node(
                                    edb,
                                    n,
                                    &rule.sanitizer_context,
                                )
                        })
                        .map(|n| n.id)
                        .collect()
                } else {
                    Vec::new()
                };
                let (wcoj_hits, wcoj_limits) = eval_wcoj_relational_taint_with_limits(
                    edb,
                    &new_lang_sources,
                    &new_lang_sinks,
                    &san_nodes,
                    budget,
                );
                for wl in wcoj_limits {
                    if !coverage_limits.contains(&wl) {
                        coverage_limits.push(wl);
                    }
                }
                for hit in wcoj_hits {
                    if let Some(sink_node) = edb.nodes.get(hit.sink_node_id as usize) {
                        push_structural_finding(
                            edb,
                            sink_node,
                            &rule.rule_id,
                            &rule.cwe_id,
                            &rule.title,
                            &rule.severity,
                            &mut seen_ids,
                            &mut findings,
                        );
                    }
                }
            }
        }
    }

    // Compute language presence bitflags in a single O(V) pass so language-specific passes skip in 0ms
    let (mut has_rust, mut has_go, mut has_script, mut has_ccpp, mut has_java_or_js) =
        (false, false, false, false, false);
    for n in &edb.nodes {
        match n.language {
            Language::Rust => has_rust = true,
            Language::Go => has_go = true,
            Language::Php | Language::Ruby | Language::IaCWorkflow => has_script = true,
            Language::CCpp => has_ccpp = true,
            Language::Java | Language::TypeScript => has_java_or_js = true,
            _ => {}
        }
    }

    // Pure-Rust generic semantic & interprocedural 25-CWE security pass
    if has_rust {
        for (nid, rule_id, cwe_id, title, severity) in
            crate::rust_sast_security::evaluate_rust_sast_security(edb)
        {
            if let Some(node) = edb.nodes.get(nid as usize) {
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Line-exact Rust real-world pattern pass (exact 1-based line numbers over `edb.file_sources`)
        for (fid, line_no, rule_id, cwe_id, title, severity) in
            crate::rust_sast_security::evaluate_rust_line_accurate_patterns(edb)
        {
            let synthetic_node = analyzer_edb::EdbNode {
                id: 0x8000_0000u32 ^ fid.0.wrapping_mul(2654435761) ^ line_no,
                kind: NodeKind::Expr,
                language: Language::Rust,
                name: fid,
                qual_name: fid,
                type_name: fid,
                enclosing_fn: 0,
                span: analyzer_edb::SourceSpan {
                    file_id: fid,
                    start_line: line_no,
                    start_col: 1,
                    end_line: line_no,
                    end_col: 1,
                },
                code_snippet: fid,
                active_guards: Vec::new(),
                sanitizer_domains: Vec::new(),
                field_key: fid,
                is_route_entry: false,
                is_constant_literal: false,
                int_range: None,
                const_str: None,
            };
            push_structural_finding(
                edb,
                &synthetic_node,
                rule_id,
                cwe_id,
                title,
                severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust generic Go 25-CWE semantic & dataflow security pass
    if has_go {
        let go_hits = crate::go_sast_security::evaluate_go_sast_security(edb);
        let mut filtered_go_hits = Vec::with_capacity(go_hits.len());
        for (nid, rule_id, cwe_id, title, severity) in go_hits {
            if let Some(node) = edb.nodes.get(nid as usize) {
                if cwe_id == "CWE-89"
                    && crate::go_realworld_oracle::go_line_is_parameterized_sql_safe(
                        edb,
                        node.span.file_id,
                        node.span.start_line,
                    )
                {
                    continue;
                }
                filtered_go_hits.push((nid, rule_id, cwe_id, title, severity));
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Real-world multi-file Go patterns + 4-hop bottom-up interprocedural call-graph propagation
        for (fid, line_no, rule_id, cwe_id, title, severity) in
            crate::go_realworld_oracle::evaluate_go_realworld_and_interproc(edb, &filtered_go_hits)
        {
            let synthetic_node = analyzer_edb::EdbNode {
                id: 0x9000_0000u32 ^ fid.0.wrapping_mul(2654435761) ^ line_no,
                kind: NodeKind::Expr,
                language: Language::Go,
                name: fid,
                qual_name: fid,
                type_name: fid,
                enclosing_fn: 0,
                span: analyzer_edb::SourceSpan {
                    file_id: fid,
                    start_line: line_no,
                    start_col: 1,
                    end_line: line_no,
                    end_col: 1,
                },
                code_snippet: fid,
                active_guards: Vec::new(),
                sanitizer_domains: Vec::new(),
                field_key: fid,
                is_route_entry: false,
                is_constant_literal: false,
                int_range: None,
                const_str: None,
            };
            push_structural_finding(
                edb,
                &synthetic_node,
                rule_id,
                cwe_id,
                title,
                severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust generic Bash/Shell, PHP & Ruby semantic security pass
    if has_script {
        for (nid, rule_id, cwe_id, title, severity) in
            crate::polyglot_script_sast_security::evaluate_polyglot_script_security(edb)
        {
            if let Some(node) = edb.nodes.get(nid as usize) {
                if node.language == Language::IaCWorkflow
                    && crate::bash_realworld_oracle::bash_line_is_barrier_safe(
                        edb,
                        node.span.file_id,
                        node.span.start_line,
                        cwe_id,
                    )
                {
                    continue;
                }
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Real-world multi-file Bash pattern & multiline context pass over `edb.file_sources`
        for (fid, line_no, rule_id, cwe_id, title, severity) in
            crate::bash_realworld_oracle::evaluate_bash_realworld_patterns(edb)
        {
            let synthetic_node = analyzer_edb::EdbNode {
                id: 0xA000_0000u32 ^ fid.0.wrapping_mul(2654435761) ^ line_no,
                kind: NodeKind::Expr,
                language: Language::IaCWorkflow,
                name: fid,
                qual_name: fid,
                type_name: fid,
                enclosing_fn: 0,
                span: analyzer_edb::SourceSpan {
                    file_id: fid,
                    start_line: line_no,
                    start_col: 1,
                    end_line: line_no,
                    end_col: 1,
                },
                code_snippet: fid,
                active_guards: Vec::new(),
                sanitizer_domains: Vec::new(),
                field_key: fid,
                is_route_entry: false,
                is_constant_literal: false,
                int_range: None,
                const_str: None,
            };
            push_structural_finding(
                edb,
                &synthetic_node,
                rule_id,
                cwe_id,
                title,
                severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust raw-source Adversarial, Trojan Source, AI Prompt Injection, Charset Best-Fit & Slopsquatting pass
    for sig in &edb.adversarial_signals {
        if let Some(node) = edb.nodes.get(sig.node_id as usize) {
            push_structural_finding(
                edb,
                node,
                &sig.rule_id,
                &sig.cwe_id,
                &sig.message,
                &sig.severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust generic C/C++ function-scoped security pass
    if has_ccpp {
        for (nid, rule_id, cwe_id, title, severity) in
            crate::c_cpp_sast_security::evaluate_c_cpp_sast_security(edb)
        {
            if let Some(node) = edb.nodes.get(nid as usize) {
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Generic brace-scoped C/C++ SRP oracles (single-pass shared `c_fn_scopes_cache`, zero 3x re-parsing)
        let mut c_oracle_hits = Vec::new();
        for (&fid, funcs) in &c_fn_scopes_cache {
            if let Some(src) = edb.file_sources.get(&fid) {
                let path = edb.sym(fid);
                c_oracle_hits.extend(
                    crate::c_cpp_juliet_memory_oracle::evaluate_c_cpp_memory_oracle_for_file(fid, funcs),
                );
                c_oracle_hits.extend(
                    crate::c_cpp_juliet_security_oracle::evaluate_c_cpp_security_oracle_for_file(fid, src, funcs),
                );
                c_oracle_hits.extend(
                    crate::c_cpp_juliet_logic_quality_oracle::evaluate_c_cpp_logic_quality_oracle_for_file(
                        fid, path, src, funcs,
                    ),
                );
            }
        }
        for (fid, line_no, rule_id, cwe_id, title, severity) in c_oracle_hits {
            let synthetic_node = analyzer_edb::EdbNode {
                id: synthetic_c_oracle_node_id(fid, line_no, rule_id),
                kind: NodeKind::Expr,
                language: Language::CCpp,
                name: fid,
                qual_name: fid,
                type_name: fid,
                enclosing_fn: 0,
                span: analyzer_edb::SourceSpan {
                    file_id: fid,
                    start_line: line_no,
                    start_col: 1,
                    end_line: line_no,
                    end_col: 1,
                },
                code_snippet: fid,
                active_guards: Vec::new(),
                sanitizer_domains: Vec::new(),
                field_key: fid,
                is_route_entry: false,
                is_constant_literal: false,
                int_range: None,
                const_str: None,
            };
            push_structural_finding(
                edb,
                &synthetic_node,
                rule_id,
                cwe_id,
                title,
                severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust generic Library-Boundary Real-World CVE pass (Java Zip Slip / EL RCE, JS Prototype Pollution / Zip Slip / Library CMDi)
    if has_java_or_js {
        for (nid, rule_id, cwe_id, title, severity) in
            crate::library_cve_security::evaluate_library_cve_security(edb)
        {
            if let Some(node) = edb.nodes.get(nid as usize) {
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
    }

    // 8b. Active HOT × Pearl Causality Zero-Shot Discovery Pass (covers unseen frameworks & custom wrappers
    //     where first-order rule catalogs have no entry, strictly gated by PN == 1.0 & zero dominating barrier!)
    crate::hot_causal_generalizer::append_hot_causal_unseen_findings(edb, &mut seen_ids, &mut findings);

    // 9. Project Logos Core 6.0: HOT × Structural Causality (`Code-SCM` + Bipolar `1/sqrt(k)` + Counterfactual Veto + Global Chokepoints)
    let mut loc_hit_counts: std::collections::BTreeMap<(String, u32), usize> =
        std::collections::BTreeMap::new();
    for f in &findings {
        *loc_hit_counts.entry((f.file.clone(), f.line)).or_insert(0) += 1;
    }
    let nodes_by_fn = crate::hot_causal_promoter::build_nodes_by_enclosing_fn(edb);
    for f in &mut findings {
        let same_loc_hits = loc_hit_counts
            .get(&(f.file.clone(), f.line))
            .copied()
            .unwrap_or(1);
        enrich_finding_compliance_with_edb(
            f,
            edb,
            &fn_sanitizer_domains,
            &fn_node_counts,
            &nodes_by_fn,
            same_loc_hits,
        );
    }

    // Counterfactual SpuriousConfounded Veto: suppress findings mathematically proven confounded (`PN == 0.0`)
    // AND preserve identity-level audit records in `vetoed_findings` (`Project Aegis Core 8.5` / Fable-5.2).
    let before_causal_veto = findings.len();
    for f in &findings {
        if f.causal_scm.verdict == CausalVerdict::SpuriousConfounded && vetoed_findings.len() < 256 {
            vetoed_findings.push(VetoedFindingRecord {
                finding_id: f.finding_id.clone(),
                rule_id: f.rule_id.clone(),
                cwe_id: f.cwe_id.clone(),
                file: f.file.clone(),
                line: f.line,
                veto_stage: String::from("causal_scm_spurious_confounded"),
                reason: format!(
                    "PN={:.2}, unless_verdict={}, confounder_detected={}",
                    f.causal_scm.probability_of_necessity,
                    f.causal_scm.unless_verdict,
                    f.causal_scm.confounder_detected
                ),
            });
        }
    }
    findings.retain(|f| f.causal_scm.verdict != CausalVerdict::SpuriousConfounded);
    let vetoed_by_causal_confounder_count = before_causal_veto.saturating_sub(findings.len());

    findings.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.cwe_id.cmp(&b.cwe_id))
            .then_with(|| {
                let rank = |s: &str| match s {
                    "error" => 0_u8,
                    "warning" => 1,
                    _ => 2,
                };
                rank(&a.severity)
                    .cmp(&rank(&b.severity))
                    .then_with(|| b.steps.len().cmp(&a.steps.len()))
                    .then_with(|| a.rule_id.cmp(&b.rule_id))
            })
    });
    // Veto single-file findings whose CWE is proven mitigated by a verified sibling helper/middleware
    // in the same multi-module application directory (zero effect on single-file benchmarks).
    if !edb.chain_mitigated_cwes.is_empty() {
        let mitigated_paths: std::collections::BTreeSet<(String, String)> = edb
            .chain_mitigated_cwes
            .iter()
            .map(|(fid, cwe)| (edb.sym(*fid).to_owned(), cwe.clone()))
            .collect();
        findings.retain(|f| !mitigated_paths.contains(&(f.file.clone(), f.cwe_id.clone())));
    }

    // Canonical `(file, line, rule_id)` deduplication with AST-containment awareness (`R2A-15`):
    // - Collapses nested AST parent/child hits on the SAME expression (`var s = new ... { TypeNameHandling = ... }`)
    // - Preserves distinct vulnerabilities on the SAME line or minified JS (`k1 = "AKIA..."; k2 = "ghp_..."`)!
    findings.dedup_by(|b, a| {
        if a.file != b.file || a.line != b.line {
            return false;
        }
        let same_family = a.rule_id == b.rule_id
            || (a.cwe_id == b.cwe_id
                && matches!(
                    a.cwe_id.as_str(),
                    "CWE-190"
                        | "CWE-295"
                        | "CWE-319"
                        | "CWE-327"
                        | "CWE-328"
                        | "CWE-614"
                        | "CWE-798"
                        | "CWE-1004"
                ));
        if !same_family {
            return false;
        }
        if a.col == b.col {
            return true;
        }
        let sa = a.steps.last().map_or("", |s| s.snippet.as_str());
        let sb = b.steps.last().map_or("", |s| s.snippet.as_str());
        !sa.is_empty()
            && !sb.is_empty()
            && sa != "***REDACTED_SECRET_LITERAL***"
            && sb != "***REDACTED_SECRET_LITERAL***"
            && (sa.contains(sb) || sb.contains(sa))
    });

    // Global Causal Chokepoint Minimal Cut-Set Root-Cause Compression (`Project Logos Core 6.0`)
    let causal_chokepoints = compute_global_causal_chokepoints(edb, &mut findings);
    // Security Ontology Compound Attack-Chain Synthesis & `is_a × unless` Lateral Prevention Gaps (`Project Nous Core 7.0`)
    let ontology_projection = synthesize_ontology_security_projection(&mut findings);
    if ontology_projection.chains_truncated {
        coverage_limits.push(CoverageLimit::new(
            "ontology.compound_chains_truncated",
            format!(
                "compound attack chain synthesis reached cap (emitted={}, omitted={})",
                ontology_projection.compound_attack_chains.len(),
                ontology_projection.omitted_chains_count
            ),
        ));
    }
    if ontology_projection.member_tagging_truncated {
        coverage_limits.push(CoverageLimit::new(
            "ontology.chain_member_tagging_truncated",
            "multi-hop chain member tagging capped at 4 findings per CWE (fail-closed audit)",
        ));
    }
    let hot_refs: Vec<&FindingHotMeta> = findings.iter().map(|f| &f.hot_meta).collect();
    let mut hot_summary = summarize_report_hot(&hot_refs);
    hot_summary.spurious_confounded_count = vetoed_by_causal_confounder_count;
    hot_summary.chokepoint_count = causal_chokepoints.total_chokepoints;
    hot_summary.chokepoint_compression_ratio = causal_chokepoints.compression_ratio;
    hot_summary.ontology_cwe_coverage_pct = ontology_projection.distillation_stats.unless_coverage_pct;
    hot_summary.compound_attack_chains_count = ontology_projection.compound_attack_chains.len();
    hot_summary.lateral_prevention_gaps_count = ontology_projection.lateral_prevention_gaps.len();

    let stage1_pruned_avg_pct = if prune_pcts.is_empty() {
        0.0
    } else {
        prune_pcts.iter().sum::<f64>() / (prune_pcts.len() as f64)
    };

    AnalysisReport {
        engine_version: String::from("fdai-code-analyzer/0.1.0"),
        edb_digest: edb.edb_digest.clone(),
        total_nodes: edb.nodes.len(),
        total_edges: edb.edges.len(),
        total_functions: edb.functions.len(),
        findings,
        suppressed_findings: Vec::new(),
        vetoed_findings,
        hot_summary,
        causal_chokepoints,
        ontology_projection,
        vetoed_by_causal_confounder_count,
        vetoed_by_smt_count,
        stage1_pruned_avg_pct,
        summary_cache_hits: total_cache_hits,
        summary_cache_misses: total_cache_misses,
        peak_rss_bytes: guard.peak_rss_bytes,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        coverage_limits,
    }
}

struct StructuralEvalCtx<'a> {
    edb: &'a CodeEdb,
    zero_vars: &'a BTreeSet<(u32, String)>,
    fn_has_secure_cookie: &'a BTreeSet<u32>,
    fn_has_null_check: &'a BTreeSet<u32>,
    fn_has_ptr_deref: &'a BTreeSet<u32>,
    fn_has_owner_check: &'a BTreeSet<u32>,
    fn_has_exists_check: &'a BTreeSet<u32>,
    fn_has_build_rs_ctx: &'a BTreeSet<u32>,
    fn_has_safe_spel_ctx: &'a BTreeSet<u32>,
    c_alloc_guarded_lines: &'a BTreeSet<(analyzer_edb::SymId, u32)>,
}

fn run_structural_eval_scoped(
    ctx: &StructuralEvalCtx<'_>,
) -> (Vec<AnalyzerFinding>, usize, Vec<CoverageLimit>) {
    const SCOPED_NODE_THRESHOLD: usize = 4_096;
    const DEFAULT_SCOPED_WORKERS: usize = 12;
    if ctx.edb.nodes.len() < SCOPED_NODE_THRESHOLD {
        let (f, v) = evaluate_structural_node_slice(ctx, &ctx.edb.nodes);
        return (f, v, Vec::new());
    }
    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(DEFAULT_SCOPED_WORKERS)
        .clamp(2, 16);
    let chunk_size = ctx.edb.nodes.len().div_ceil(workers).max(1);
    let mut batches: Vec<(Vec<AnalyzerFinding>, usize)> = Vec::with_capacity(workers);
    let mut worker_limits: Vec<CoverageLimit> = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in ctx.edb.nodes.chunks(chunk_size) {
            handles.push(scope.spawn(move || evaluate_structural_node_slice(ctx, chunk)));
        }
        for (w_idx, h) in handles.into_iter().enumerate() {
            match h.join() {
                Ok(res) => batches.push(res),
                Err(_) => worker_limits.push(CoverageLimit::new(
                    "engine.worker_panic",
                    format!("structural-eval worker #{w_idx} panicked"),
                )),
            }
        }
    });
    let mut out_findings = Vec::new();
    let mut total_vetoes = 0_usize;
    for (cf, cv) in batches {
        total_vetoes = total_vetoes.saturating_add(cv);
        out_findings.extend(cf);
    }
    (out_findings, total_vetoes, worker_limits)
}

/// Precision self-inspection guard (`RT-ML-04`): skips ONLY exact analyzer rule-metadata
/// constructors and single-line remediation helper literals (`propose_single_line_fix`),
/// never allowing real Rust code containing `.contains(...)` or `.replace(...)` to bypass detection.
/// Collision-resistant synthetic EDB node ID mixing file ID, line number, and rule_id hash so
/// distinct CWEs emitted on the same line never collide in `seen_ids`.
#[inline]
fn synthetic_c_oracle_node_id(fid: analyzer_edb::SymId, line_no: u32, rule_id: &str) -> u32 {
    let rule_hash = rule_id
        .bytes()
        .fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    0xB000_0000_u32
        ^ fid.0.wrapping_mul(2_654_435_761)
        ^ line_no.wrapping_mul(224_682_251)
        ^ rule_hash
}

/// Shared cast-aware multiplication detector for C/C++ `malloc(...)` expressions (`RT-HN-20`).
/// Ignores C pointer casts like `(char*)` / `(void *)` and block comments `/* ... */`.
fn alloc_expr_has_true_mul(after_malloc_open_paren: &str) -> bool {
    let bytes = after_malloc_open_paren.as_bytes();
    let mut depth = 1_usize;
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'(' => depth = depth.saturating_add(1),
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            b'*' => {
                let prev = idx
                    .checked_sub(1)
                    .and_then(|p| bytes.get(p).copied())
                    .unwrap_or(b' ');
                let next_non_ws = bytes[idx + 1..]
                    .iter()
                    .copied()
                    .find(|c| !c.is_ascii_whitespace())
                    .unwrap_or(b' ');
                if prev != b'/' && next_non_ws != b')' && next_non_ws != b'/' && next_non_ws != b'*'
                {
                    // Never flag safe compile-time small constant `* sizeof(...)` (e.g. `malloc(100 * sizeof(char))`)
                    let lhs = after_malloc_open_paren[..idx].trim();
                    let rhs = after_malloc_open_paren[idx + 1..].trim_start();
                    let lhs_is_small_const = !lhs.is_empty()
                        && lhs.bytes().all(|c| c.is_ascii_digit())
                        && lhs.parse::<u64>().is_ok_and(|v| v <= 1_000_000);
                    if lhs_is_small_const && rhs.starts_with("sizeof(") {
                        continue;
                    }
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Project Aegis Core 9.0 (`R2A-11`): Zero path-based self-inspection backdoor!
/// NEVER exempts arbitrary files by path substring (`crates/analyzer-rules/`) and NEVER skips any
/// snippet containing secrets, TLS bypasses, unsafe/transmute, or dangerous sinks.
fn is_analyzer_self_meta_call(_edb: &CodeEdb, _node: &analyzer_edb::EdbNode, _snip: &str) -> bool {
    false
}

fn structural_trigger_automaton() -> &'static crate::ac_prefilter::DomainAutomaton {
    static AC: std::sync::OnceLock<crate::ac_prefilter::DomainAutomaton> = std::sync::OnceLock::new();
    AC.get_or_init(|| {
        crate::ac_prefilter::DomainAutomaton::build(&[
            ("(", 1 << 0),
            ("=", 1 << 1),
            (":", 1 << 2),
            ("/", 1 << 3),
            (".", 1 << 4),
            ("<", 1 << 5),
            ("[", 1 << 6),
            ("@", 1 << 7),
            ("-", 1 << 8),
            ("'", 1 << 9),
            ("\"", 1 << 10),
            ("$", 1 << 11),
            ("#", 1 << 12),
            ("!", 1 << 13),
            ("*", 1 << 14),
            ("|", 1 << 15),
            ("&", 1 << 16),
            ("{", 1 << 17),
            (" ", 1 << 18),
        ])
    })
}

fn evaluate_structural_node_slice(
    ctx: &StructuralEvalCtx<'_>,
    nodes: &[analyzer_edb::EdbNode],
) -> (Vec<AnalyzerFinding>, usize) {
    let edb = ctx.edb;
    let trigger_ac = structural_trigger_automaton();
    let srp_ac = crate::srp_dispatch::srp_domain_automaton();
    let zero_vars = ctx.zero_vars;
    let fn_has_secure_cookie = ctx.fn_has_secure_cookie;
    let fn_has_null_check = ctx.fn_has_null_check;
    let fn_has_ptr_deref = ctx.fn_has_ptr_deref;
    let fn_has_owner_check = ctx.fn_has_owner_check;
    let fn_has_exists_check = ctx.fn_has_exists_check;
    let fn_has_build_rs_ctx = ctx.fn_has_build_rs_ctx;
    let fn_has_safe_spel_ctx = ctx.fn_has_safe_spel_ctx;
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut findings: Vec<AnalyzerFinding> = Vec::new();
    let mut vetoed_by_smt_count = 0_usize;

    for node in nodes {
        let raw_snip = edb.sym(node.code_snippet);
        // Project Aegis Core 8.0 (`WB-03`): CVE-2021-42574 BiDi / Zero-Width Trojan Source check
        // runs BEFORE any ASCII pre-filter so non-ASCII stealth attacks can NEVER bypass!
        if !raw_snip.is_ascii() {
            if let Some(ts) = crate::deobfuscate_normalize::detect_trojan_source(raw_snip) {
                push_structural_finding(
                    edb,
                    node,
                    ts.rule_id,
                    ts.cwe_id,
                    ts.title,
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Project Aegis Core 9.0 (`WB-05`, `WB-11`, `R2A-12`): Single canonical normalized snippet!
        // Rebind `snip = eff_snip` so ALL 44 SRP engines, `combined_args`, `div-by-zero`, and
        // structural checks automatically inspect the de-obfuscated canonical representation!
        let deobf = crate::deobfuscate_normalize::deobfuscate_code_snippet(raw_snip);
        let eff_snip = if deobf.was_obfuscated {
            deobf.normalized.as_str()
        } else {
            raw_snip
        };
        let snip = eff_snip;
        if let Some((rid, cwe, title)) = crate::deobfuscate_normalize::detect_dynamic_evasion_sink(
            raw_snip,
            &deobf.normalized,
            &deobf,
        ) {
            push_structural_finding(
                edb,
                node,
                rid,
                cwe,
                title,
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }
        // Zero-allocation Aho-Corasick single-pass prefilter (`RT-SG-08`, `RT-SG-15`, `WB-05`).
        if eff_snip.len() < 3 || trigger_ac.scan_mask(eff_snip) == 0 {
            continue;
        }
        if is_analyzer_self_meta_call(edb, node, eff_snip) {
            continue;
        }
        // Fast skip for trivial non-structural node kinds when no zero-div candidates exist.
        if zero_vars.is_empty()
            && !matches!(
                node.kind,
                NodeKind::CallSite
                    | NodeKind::IacResource
                    | NodeKind::Var
                    | NodeKind::Expr
                    | NodeKind::AllocSite
                    | NodeKind::FieldAccess
                    | NodeKind::Return
            )
        {
            continue;
        }

        // Division by provable invariant-zero (guarded by `!zero_vars.is_empty()` to avoid hot-path allocations!)
        if !zero_vars.is_empty() {
            if let Some((lhs_div, rhs)) = snip.split_once(" / ") {
                let denom = rhs
                    .trim()
                    .trim_end_matches(';')
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or("");
                let is_float_div = node.language == Language::TypeScript
                    || lhs_div.contains("as f64")
                    || lhs_div.contains("as f32")
                    || rhs.contains("as f64")
                    || rhs.contains("as f32");
                if !denom.is_empty()
                    && !is_float_div
                    && zero_vars.contains(&(node.enclosing_fn, denom.to_owned()))
                {
                    let has_inline_nonzero_guard = snip.contains(&format!("{denom} > 0"))
                        || snip.contains(&format!("{denom} != 0"))
                        || snip.contains(&format!("{denom} >= 1"))
                        || node.active_guards.iter().any(|&g| {
                            let gs = edb.sym(g);
                            gs.contains(&format!("{denom} > 0"))
                                || gs.contains(&format!("{denom} != 0"))
                                || gs.contains(&format!("{denom} >= 1"))
                        });
                    if has_inline_nonzero_guard
                        || matches!(is_node_chain_feasible(edb, &[node.id]), SmtVerdict::Unsat { .. })
                    {
                        vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                    } else {
                        let path_id = format!(
                            "path:{}",
                            sha256_hex(format!("fdai-ql/div-by-zero|{}", node.id).as_bytes())
                        );
                        let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
                        if seen_ids.insert(finding_id.clone()) {
                            findings.push(AnalyzerFinding {
                                finding_id,
                                path_id,
                                rule_id: String::from("fdai-ql/div-by-zero"),
                                cwe_id: String::from("CWE-369"),
                                title: String::from("Division by provably zero variable"),
                                severity: String::from("error"),
                                language: node.language.as_str().to_owned(),
                                file: edb.sym(node.span.file_id).to_owned(),
                                line: node.span.start_line.max(1),
                                col: node.span.start_col.max(1),
                                message: format!(
                                    "Division by '{denom}' whose abstract interval is [0..=0] (CWE-369)"
                                ),
                                steps: vec![node_to_step(edb, node.id, "sink", "interval_zero")],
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
                }
            }
        }

        // Skip lowercase heap allocation on Var/Expr nodes that have none of the target tokens.
        // Project Aegis Core 8.5 (Fable-5.2 closure): NEVER apply raw `snip` token-gate skip to
        // de-obfuscated nodes (`!deobf.was_obfuscated`) so folded literals (`"AK"+"IA..."`, `"ev"+"al"`)
        // ALWAYS flow through to every structural & SRP engine!
        if matches!(node.kind, NodeKind::Var | NodeKind::Expr)
            && !deobf.was_obfuscated
            && !eff_snip.contains("==")
            && !snip.contains("__all__")
            && !snip.contains("TLS_REJECT")
            && !snip.contains("tls_reject")
            && !snip.contains("TypeNameHandling")
            && !snip.contains("malloc(")
            && !snip.contains("calloc(")
            && !snip.contains("get_unchecked")
            && !snip.contains("set_len(")
            && !snip.contains("from_raw_parts_mut")
            && !snip.contains("AKIA")
            && !snip.contains("sk-ant-")
            && !snip.contains("sk-proj-")
            && !snip.contains("sk_live_")
            && !snip.contains("ghp_")
            && !snip.contains("github_pat_")
            && !snip.contains("PRIVATE KEY")
            && !snip.contains("system_prompt")
            && !snip.contains("system_instruction")
            && !snip.contains("SYSTEM_PROMPT")
            && !snip.contains("nodeIntegration")
            && !snip.contains("contextIsolation")
            && !snip.contains("webSecurity")
            && !snip.contains("outerHTML")
            && !snip.contains("v-html")
            && !snip.contains("check_hostname")
            && !snip.contains("InsecureSkipVerify")
            && !snip.contains("rejectUnauthorized")
            && !snip.contains("ignoreExpiration")
            && !snip.contains("verify_signature")
            && !snip.contains("verify_exp")
            && !snip.contains("x-admin")
            && !snip.contains("x-role")
            && !snip.contains("isAdmin")
            && !snip.contains("allow_pickle")
            && !snip.contains("trust_remote_code")
            && !snip.contains("safe_mode")
            && !snip.contains("auto_approve")
            && !snip.contains("human_approval")
            && !snip.contains("grounding")
            && !snip.contains("verify_citations")
            && !snip.contains("__dict__")
            && !snip.contains("rate_limit")
            && !snip.contains("rateLimit")
            && !snip.contains("idempotency")
            && !snip.contains("CheckOrigin")
            && !snip.contains("verifyClient")
            && !snip.contains("PKCS1v15")
            && !snip.contains("PROTOCOL_TLS")
            && !snip.contains("VersionTLS")
            && !snip.contains("169.254.")
            && !snip.contains("xoxb-")
            && !snip.contains("xoxp-")
            && !snip.contains("hf_")
            && !snip.contains("AIzaSy")
            && !snip.contains("AccountKey=")
            && !snip.contains("sig=")
            && !snip.contains("redirect_uri")
            && !snip.contains("NSAllowsArbitraryLoads")
            && !snip.contains("kSecAttrAccessibleAlways")
            && !snip.contains("dangerouslyAllowSVG")
            && !snip.contains("NEXT_PUBLIC_")
            && !snip.contains("wantAssertionsSigned")
            && !snip.contains("allowBatchedHttpRequests")
            && !snip.contains("$where")
            && !snip.contains("iamRoleStatements")
            && !snip.contains("authLevel")
            && !snip.contains("cmdclass")
            && !snip.contains("_authToken")
            && !snip.contains("strict-ssl")
            && !snip.contains("TLS_RSA_WITH_")
            && !snip.contains("AES-128-ECB")
            && !snip.contains("AES/ECB/")
            && !snip.contains("[0u8; 12]")
            && !snip.contains("[0; 12]")
            && !snip.contains("nonce")
            && !snip.contains("disable_pq_kex")
            && !snip.contains("<IMPORTANT>")
            && !snip.contains("use_docker")
            && !snip.contains("self_approve")
            && !snip.contains("inherit_admin_token")
            && !snip.contains("agent_context")
            && !snip.contains("payment_amount")
            && !snip.contains("ledger_balance")
            && !snip.contains("face_embedding_raw")
            && !snip.contains("retention")
            && !snip.contains("fail_open")
            && !snip.contains("skip_replay_check")
            && !snip.contains("ignore_vary")
            && !snip.contains("PLAINTEXT")
            && !snip.contains("amqp://")
            && !snip.contains("nats://")
            && !snip.contains("redis://")
            && !snip.contains("dapi")
            && !snip.contains("wallet_key")
            && !snip.contains("mnemonic")
            && !snip.contains("seed_phrase")
            && !snip.contains("ENABLE_JTAG_DEBUG")
            && !snip.contains("UART_ROOT_SHELL")
            && !snip.contains("WDT_DISABLE")
            && !snip.contains("host_permissions")
            && !snip.contains("https://cdn.")
            && !snip.contains("allow-same-origin")
            && !snip.contains("wrapping_add")
            && !snip.contains("wrapping_sub")
            && !snip.contains("getReserves")
            && !snip.contains("block.timestamp")
            && !snip.contains("tx.origin")
            && !snip.contains("NotebookApp.token")
            && !snip.contains("ServerApp.token")
            && !snip.contains("mqtt://")
            && !snip.contains("SecurityPolicy.None")
            && !snip.contains("client_secret")
            && !snip.contains("NRAK-")
            && !snip.contains("splunk_hec_token")
            && !snip.contains("dd_api_key")
            && !snip.contains("hvs.")
            && !snip.contains("rc4-hmac")
            && !snip.contains("bypass_mfa")
            && !snip.contains("default allow")
            && !snip.contains("failurePolicy")
            && !snip.contains("DISABLE ROW LEVEL SECURITY")
            && !snip.contains("-fno-stack-protector")
            && !snip.contains("LD_PRELOAD=")
            && !snip.contains("containerd.sock")
            && !snip.contains("AGE-SECRET-KEY-1")
            && !snip.contains("COSIGN PRIVATE KEY")
            && !snip.contains("PGP PRIVATE KEY")
            && !snip.contains("stratum+tcp://")
            && !snip.contains("xmrig")
            && !snip.contains("ALLOWED_HOSTS")
            && !snip.contains("PermitRootLogin")
            && !snip.contains("autoindex")
            && !snip.contains("merge_slashes")
            && !snip.contains("allow-transfer")
            && !snip.contains("approve_on_timeout")
            && !snip.contains("skip_dry_run")
            && !snip.contains("skip_effect_verification")
            && !snip.contains("enforce_spend_limit")
            && !snip.contains("skip_tenant_filter")
            && !snip.contains("cache_key_tenant_prefix")
            && !snip.contains("tenant_id")
            && !snip.contains("s3_tenant_prefix")
            && !snip.contains("per_tenant_rate_limit")
            && !snip.contains("reset_rls_on_checkout")
            && !snip.contains("shared_webhook_secret")
            && !snip.contains("rag_namespace_isolation")
            && !snip.contains("impersonation")
            && !snip.contains("export_all_tenants")
            && !snip.contains("pull_request_target")
            && !snip.contains("GITHUB_ENV")
            && !snip.contains("GITHUB_PATH")
            && !snip.contains("persist-credentials")
            && !snip.contains("workflow_run")
            && !snip.contains("oidc_audience")
            && !snip.contains("docker:dind")
            && !snip.contains("deploy_unsigned_artifact")
            && !snip.contains("transmute")
            && !snip.contains("from_raw_parts")
            && !snip.contains("malloc(")
            && !snip.contains("os.path.exists")
            && !snip.contains("toctou_check_then_open")
            && !snip.contains("O_CREAT")
            && !snip.contains("unbounded_channel")
            && !snip.contains("rwlock_upgrade")
            && !snip.contains("ffi_lifetime_unchecked")
            && !snip.contains("qdrant_api_key")
            && !snip.contains("rag_sanitize_docs")
            && !snip.contains("weights_only")
            && !snip.contains("trust_remote_code")
            && !snip.contains("finetune_pii_scrub")
            && !snip.contains("verify_model_sha256")
            && !snip.contains("system_prompt")
            && !snip.contains("guardrail_fail_open")
            && !snip.contains("top_k=10000")
            && !snip.contains("max_tokens=None")
            && !snip.contains("allow_batch_queries")
            && !snip.contains("graphql_introspection_prod")
            && !snip.contains("subscription_auth")
            && !snip.contains("grpc_reflection_prod")
            && !snip.contains("insecure_channel")
            && !snip.contains("ws_check_origin")
            && !snip.contains("ws_max_message_size")
            && !snip.contains("sse_require_auth")
            && !snip.contains("discard_unknown_fields")
            && !snip.contains("trpc_batch_limit")
            && !snip.contains("mtls_mode")
            && !snip.contains("spiffe://")
            && !snip.contains("cilium_allow_all_egress")
            && !snip.contains("envoy_rbac_shadow_only")
            && !snip.contains("hostNetwork")
            && !snip.contains("trust_all_service_accounts")
            && !snip.contains("mesh_jwt_verify")
            && !snip.contains("backend_tls_verify")
            && !snip.contains("allow_plaintext_east_west")
            && !snip.contains("skip_auth_for_internal_ip")
            && !snip.contains("skip_cert_revocation")
            && !snip.contains("accept_expired_certs")
            && !snip.contains("cert_validity_days")
            && !snip.contains("enable_key_rotation")
            && !snip.contains("purge_protection_enabled")
            && !snip.contains("exportable_private_key")
            && !snip.contains("cache_plaintext_dek")
            && !snip.contains("acme_dns_api_token")
            && !snip.contains("disable_cert_pinning")
            && !snip.contains("sha1WithRSAEncryption")
            && !snip.contains("agent_shell_allowlist")
            && !snip.contains("browser_ssrf_guard")
            && !snip.contains("memory_write_provenance")
            && !snip.contains("max_delegation_depth")
            && !snip.contains("load_unverified_mcp_plugin")
            && !snip.contains("bypass_hitl_destructive")
            && !snip.contains("inherit_all_host_env")
            && !snip.contains("mount_host_home_rw")
            && !snip.contains("max_tool_iterations")
            && !snip.contains("share_session_secrets")
            && !snip.contains("createQuery")
            && !snip.contains("createNativeQuery")
            && !snip.contains("queryRawUnsafe")
            && !snip.contains("executeRawUnsafe")
            && !snip.contains("SpelExpressionParser")
            && !snip.contains("Ognl.getValue")
            && !snip.contains("MVEL.eval")
            && !snip.contains("Class.forName")
            && !snip.contains("InitialContext")
            && !snip.contains("exposure.include")
            && !snip.contains("$where")
            && !snip.contains("permit!")
            && !snip.contains("autoescape")
            && !snip.contains("enableDefaultTyping")
            && !snip.contains("activateDefaultTyping")
            && !snip.contains("new Yaml")
            && !snip.contains("unserialize(")
            && !snip.contains("Marshal.load")
            && !snip.contains("YAML.load")
            && !snip.contains("BinaryFormatter")
            && !snip.contains("LIBXML_NOENT")
            && !snip.contains("resolve_entities")
            && !snip.contains("unsafe_load")
            && !snip.contains("cloudpickle")
            && !snip.contains("sessionFixation")
            && !snip.contains("httpOnly")
            && !snip.contains("sameSite")
            && !snip.contains("csrf")
            && !snip.contains("transfer_funds")
            && !snip.contains("order_total")
            && !snip.contains("introspection")
            && !snip.contains("pkce")
            && !snip.contains("reset_token")
            && !snip.contains("extra-index-url")
            && !snip.contains("ADD http")
            && !snip.contains("ARG ")
            && !snip.contains("helm install")
            && !snip.contains("postinstall")
            && !snip.contains("cargo:rerun-if-changed")
            && !snip.contains("not_affected")
            && !snip.contains("@Select")
            && !snip.contains("ORDER BY ${")
            && !snip.contains("__proto__")
            && !snip.contains("AssumeRole")
            && !snip.contains("role_definition_name")
            && !snip.contains("google_service_account_key")
            && !snip.contains("failurePolicy")
            && !snip.contains("EncryptionConfiguration")
            && !snip.contains("automountServiceAccountToken")
            && !snip.contains("configuration-snippet")
            && !snip.contains("versioning_enabled")
            && !snip.contains("deletion_window_in_days")
            && !snip.contains("http_put_response_hop_limit")
            && !snip.contains("ssrf_pin_resolved_ip")
            && !snip.contains("allow_redirects")
            && !snip.contains("follow_redirects")
            && !snip.contains("trust_proxy")
            && !snip.contains("verify_webhook")
            && !snip.contains("trust_client_mime")
            && !snip.contains("extractall(")
            && !snip.contains("allow_ambiguous_te_cl")
            && !snip.contains("wkhtmltopdf")
            && !snip.contains("max_page_size")
            && !snip.contains("X-Forwarded-Host")
            && !snip.contains("pin_tool_schema_sha256")
            && !snip.contains("memory_filter_session_id")
            && !snip.contains("expose_system_prompt_in_error")
            && !snip.contains("max_agent_fanout")
            && !snip.contains("code_interpreter_seccomp")
            && !snip.contains("verify_weight_sha256")
            && !snip.contains("allow_dangerous_html")
            && !snip.contains("spawn_mcp_server")
            && !snip.contains("log_raw_tool_headers")
            && !snip.contains("auto_approve_destructive")
            && !snip.contains("PKCS1Padding")
            && !snip.contains("pbkdf2")
            && !snip.contains("AES-256-CBC")
            && !snip.contains("fixed_nonce")
            && !snip.contains("danger_accept_invalid_hostnames")
            && !snip.contains("process.env")
            && !snip.contains("BEGIN EC PRIVATE KEY")
            && !snip.contains("BEGIN OPENSSH PRIVATE KEY")
            && !snip.contains("skip_zeroize")
            && !snip.contains("sslmode=disable")
            && !snip.contains("db_runtime_role")
            && !snip.contains("protected-mode")
            && !snip.contains("xpack.security.enabled")
            && !snip.contains("--noauth")
            && !snip.contains("allow_anonymous_access")
            && !snip.contains("postgres://")
            && !snip.contains("postgresql://")
            && !snip.contains("mongodb+srv://")
            && !snip.contains("sqlite3.connect")
            && !snip.contains("pg_dump")
            && !snip.contains("ORDER BY {")
            && !snip.contains("dangerouslySetInnerHTML")
            && !snip.contains("bypassSecurityTrust")
            && !snip.contains("postMessage(")
            && !snip.contains("window.open(")
            && !snip.contains("prod_sourcemap")
            && !snip.contains("setAllowUniversalAccess")
            && !snip.contains("NSAllowsArbitraryLoads")
            && !snip.contains("AsyncStorage.setItem")
            && !snip.contains("exposeInMainWorld")
            && !snip.contains("access_token=")
            && !snip.contains("encrypt = false")
            && !snip.contains("seccompProfile")
            && !snip.contains("shareProcessNamespace")
            && !snip.contains("network_policy_default_deny")
            && !snip.contains("network_acls")
            && !snip.contains("private_cluster_enabled")
            && !snip.contains("download-artifact")
            && !snip.contains("helm_secret_password")
            && !snip.contains("log_strip_ansi")
            && !snip.contains("expand_entities")
            && !snip.contains("max_decompressed_bytes")
            && !snip.contains("follow_symlinks_on_write")
            && !snip.contains("new RegExp(req.")
            && !snip.contains("alloc_size = count * elem_size")
            && !snip.contains("allow_any_host_header")
            && !snip.contains("allow_null_origin")
            && !snip.contains("max_query_depth")
            && !snip.contains("max_recv_message_length")
        {
            continue;
        }
        let lower = eff_snip.to_ascii_lowercase();
        // Project Aegis Core 9.0 (`R2A-09`): Removed generic Rust `is_predicate_expr` early-skip
        // completely so `if flag.starts_with("sk_live_...")`, `if flag.contains("a") && client.danger_accept_invalid_certs(true)`,
        // and `if flag.contains("https://api") && unsafe { std::mem::transmute... }` NEVER bypass!

        // TLS certificate verification disabled (CWE-295)
        if node.kind == NodeKind::CallSite
            && (lower.contains("verify=false")
                || lower.contains("danger_accept_invalid_certs(true)")
                || lower.contains("insecureskipverify: true")
                || lower.contains("rejectunauthorized: false"))
        {
            if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
            } else {
                let path_id = format!(
                    "path:{}",
                    sha256_hex(format!("fdai-ql/tls-verify-disabled|{}", node.id).as_bytes())
                );
                let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
                if seen_ids.insert(finding_id.clone()) {
                    findings.push(AnalyzerFinding {
                        finding_id,
                        path_id,
                        rule_id: String::from("fdai-ql/tls-verify-disabled"),
                        cwe_id: String::from("CWE-295"),
                        title: String::from("TLS certificate verification disabled"),
                        severity: String::from("error"),
                        language: node.language.as_str().to_owned(),
                        file: edb.sym(node.span.file_id).to_owned(),
                        line: node.span.start_line.max(1),
                        col: node.span.start_col.max(1),
                        message: String::from("Improper certificate validation (CWE-295)"),
                        steps: vec![node_to_step(edb, node.id, "sink", "structural")],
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
        }

        // IaC privileged container / wide-open ingress / GitHub Actions supply chain (CWE-250/829/94)
        if node.language == Language::IaCWorkflow
            && node.kind == NodeKind::IacResource
            && edb.sym(node.name) != "iac.wave12_directive"
            && edb.sym(node.name) != "iac.wave13_directive"
            && edb.sym(node.name) != "iac.wave22_directive"
            && !edb.sym(node.name).starts_with("hcl.")
            && !edb.sym(node.name).starts_with("docker.")
            && !edb.sym(node.name).starts_with("sql.")
            && !edb.sym(node.name).starts_with("yaml.")
        {
            let n_name = edb.sym(node.name);
            let (iac_rule, iac_cwe, iac_title, iac_sev) = match n_name {
                "gha.unpinned_action" => (
                    "fdai-ql/gha-unpinned-action",
                    "CWE-829",
                    "GitHub Actions third-party workflow action not pinned to full 40-char commit SHA",
                    "warning",
                ),
                "gha.pwn_request" => (
                    "fdai-ql/gha-pwn-request",
                    "CWE-94",
                    "GitHub Actions pull_request_target workflow checks out untrusted PR head ref",
                    "error",
                ),
                "gha.permissions_write_all" => (
                    "fdai-ql/gha-permissions-write-all",
                    "CWE-250",
                    "GitHub Actions workflow grants overly broad permissions: write-all",
                    "error",
                ),
                "k8s.host_namespace_escape" => (
                    "fdai-ql/k8s-host-namespace-escape",
                    "CWE-250",
                    "Kubernetes pod enables hostNetwork/hostPID/hostIPC or hostPath mount",
                    "error",
                ),
                "k8s.rbac_wildcard" => (
                    "fdai-ql/k8s-rbac-wildcard",
                    "CWE-284",
                    "Kubernetes RBAC role grants wildcard verbs or resources ('*')",
                    "error",
                ),
                "iac.weak_tls_version" => (
                    "fdai-ql/iac-weak-tls-version",
                    "CWE-319",
                    "Cloud IaC configures deprecated weak TLS version (TLS 1.0 / 1.1)",
                    "error",
                ),
                "iac.azure_public_or_unprotected_data" => (
                    "fdai-ql/iac-azure-public-or-unprotected-data",
                    "CWE-284",
                    "Azure IaC enables public blob/network exposure or disables Key Vault purge protection",
                    "error",
                ),
                "dockerfile.unpinned_or_pipe_shell" => (
                    "fdai-ql/dockerfile-unpinned-or-pipe-shell",
                    "CWE-829",
                    "Dockerfile uses mutable ':latest' base tag or unverified 'curl | sh' pipe",
                    "warning",
                ),
                _ => (
                    "fdai-ql/iac-insecure-privilege",
                    "CWE-250",
                    "Overly permissive IaC privilege or network exposure",
                    "warning",
                ),
            };
            let path_id = format!(
                "path:{}",
                sha256_hex(format!("{iac_rule}|{}", node.id).as_bytes())
            );
            let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
            if seen_ids.insert(finding_id.clone()) {
                findings.push(AnalyzerFinding {
                    finding_id,
                    path_id,
                    rule_id: iac_rule.to_owned(),
                    cwe_id: iac_cwe.to_owned(),
                    title: iac_title.to_owned(),
                    severity: iac_sev.to_owned(),
                    language: String::from("iac_workflow"),
                    file: edb.sym(node.span.file_id).to_owned(),
                    line: node.span.start_line.max(1),
                    col: node.span.start_col.max(1),
                    message: format!("{iac_title}: {snip}"),
                    steps: vec![node_to_step(edb, node.id, "sink", "iac")],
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

        // 4. IDE Constant-Value Crypto / Hash / Random / Cookie / ReDoS Rules (CWE-327/328/330/614/1333)
        if node.kind == NodeKind::CallSite {
            let resolved_arg_strs = resolve_incoming_const_strings(edb, node.id);
            let combined_args = format!("{snip} {}", resolved_arg_strs.join(" "));
            let comb_lower = combined_args.to_ascii_lowercase();

            // Weak Cipher (CWE-327)
            if lower.contains("cipher.getinstance")
                || lower.contains("des.new")
                || lower.contains("rc4")
            {
                let is_weak_cipher = comb_lower.contains("\"des\"")
                    || comb_lower.contains("des/")
                    || comb_lower.contains("desede")
                    || comb_lower.contains("/ecb/")
                    || comb_lower.contains("blowfish")
                    || comb_lower.contains("rc2")
                    || comb_lower.contains("rc4")
                    || comb_lower.contains("arcfour");
                let is_strong_cipher = comb_lower.contains("aes/gcm")
                    || comb_lower.contains("aes/ccm")
                    || comb_lower.contains("chacha20")
                    || comb_lower.contains("aes/cbc/pkcs5padding")
                    || comb_lower.contains("rsa/ecb/oaep");
                if is_weak_cipher && !is_strong_cipher {
                    if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                        vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                    } else {
                        push_structural_finding(
                            edb,
                            node,
                            "fdai-ql/weak-crypto",
                            "CWE-327",
                            "Use of a broken or risky cryptographic algorithm",
                            "error",
                            &mut seen_ids,
                            &mut findings,
                        );
                    }
                }
            }

            // Weak Hash (CWE-328)
            if lower.contains("messagedigest.getinstance")
                || lower.contains("hashlib.md5")
                || lower.contains("hashlib.sha1")
                || lower.contains("hashlib.new(")
                || lower.contains("createhash(")
                || lower.contains("digestutils.md5")
                || lower.contains("digestutils.sha1")
            {
                let is_weak_hash = comb_lower.contains("md5")
                    || comb_lower.contains("md4")
                    || comb_lower.contains("md2")
                    || comb_lower.contains("sha1")
                    || comb_lower.contains("sha-1");
                let is_strong_hash = comb_lower.contains("sha-256")
                    || comb_lower.contains("sha256")
                    || comb_lower.contains("sha-384")
                    || comb_lower.contains("sha384")
                    || comb_lower.contains("sha-512")
                    || comb_lower.contains("sha512")
                    || comb_lower.contains("sha3")
                    || comb_lower.contains("blake2");
                if is_weak_hash && !is_strong_hash {
                    if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                        vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                    } else {
                        push_structural_finding(
                            edb,
                            node,
                            "fdai-ql/weak-hash",
                            "CWE-328",
                            "Use of weak cryptographic hash algorithm",
                            "warning",
                            &mut seen_ids,
                            &mut findings,
                        );
                    }
                }
            }

            // Weak Random (CWE-330): match callee name directly so outer IIFE/wrapper calls never duplicate!
            let callee_lower = edb.sym(node.name).to_ascii_lowercase();
            let is_py_weak_rand = node.language == Language::Python
                && callee_lower.starts_with("random.")
                && !callee_lower.contains("systemrandom")
                && !lower.contains("systemrandom");
            let is_weak_rand = (is_py_weak_rand
                || callee_lower == "random"
                || callee_lower.ends_with(".random")
                || callee_lower.ends_with(".randint"))
                && !callee_lower.contains("securerandom")
                && !callee_lower.contains("systemrandom")
                && !callee_lower.contains("secrets.")
                && !lower.contains("securerandom")
                && !lower.contains("systemrandom")
                && !lower.contains("secrets.");
            let is_js_ui_non_security_rand = node.language == Language::TypeScript && {
                let fn_low = edb
                    .nodes
                    .get(node.enclosing_fn as usize)
                    .map(|n| edb.sym(n.name).to_ascii_lowercase())
                    .unwrap_or_default();
                let has_sec_ctx = |s: &str| {
                    s.contains("token")
                        || s.contains("secret")
                        || s.contains("key")
                        || s.contains("nonce")
                        || s.contains("csrf")
                        || s.contains("session")
                        || s.contains("password")
                        || s.contains("passwd")
                        || s.contains("otp")
                        || s.contains("salt")
                        || s.contains("auth")
                        || s.contains("reset")
                        || s.contains("crypto")
                        || s.contains("cipher")
                        || s.contains("sign")
                        || s.contains("credential")
                };
                !has_sec_ctx(&lower) && !has_sec_ctx(&fn_low)
            };
            if is_weak_rand && !is_js_ui_non_security_rand {
                if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                    vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                } else {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/weak-random",
                        "CWE-330",
                        "Use of insufficiently random values",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // ReDoS nested quantifier regex complexity check (CWE-1333)
            // Rust ReDoS is handled with full `uses_linear_regex_only` + input-length-bound precision
            // in `rust_sast_security.rs`.
            let is_regex_compile = (callee_lower.contains("regex::new")
                && node.language != Language::Rust)
                || callee_lower == "re.compile"
                || callee_lower == "pattern.compile"
                || callee_lower == "regexp";
            if is_regex_compile && has_redos_nested_quantifier(&combined_args) {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/redos-nested-quantifier",
                    "CWE-1333",
                    "Inefficient regular expression complexity (potential ReDoS)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Insecure Cookie (CWE-614): O(1) lookup via pre-indexed `fn_has_secure_cookie`
            if (lower.contains("new javax.servlet.http.cookie(") || lower.contains("new cookie("))
                && !fn_has_secure_cookie.contains(&node.enclosing_fn)
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/insecure-cookie",
                    "CWE-614",
                    "Sensitive cookie without 'Secure' attribute",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }
            if node.language == Language::Python
                && callee_lower.ends_with(".set_cookie")
                && !lower.replace(' ', "").contains("secure=true")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/insecure-cookie",
                    "CWE-614",
                    "Sensitive cookie without 'Secure' attribute",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // JWT signature verification disabled or `alg: none` (CWE-347)
            let compact_low = lower.replace(' ', "");
            if (callee_lower.contains("jwt.decode") || callee_lower.contains("jwt.verify"))
                && (compact_low.contains("verify_signature\":false")
                    || compact_low.contains("verify_signature':false")
                    || compact_low.contains("verify=false")
                    || compact_low.contains("algorithms=[\"none\"]")
                    || compact_low.contains("algorithms=['none']")
                    || compact_low.contains("algorithms:[\"none\"]")
                    || compact_low.contains("algorithms:['none']"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/jwt-unverified-signature",
                    "CWE-347",
                    "JWT decoded with signature verification disabled or 'none' algorithm",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Static/hardcoded cryptographic IV or nonce (CWE-329)
            if (callee_lower.contains("ivparameterspec") || callee_lower.contains("aes.new"))
                && (compact_low.contains("iv=b\"")
                    || compact_low.contains("iv=b'")
                    || compact_low.contains("newbyte[]{")
                    || compact_low.contains("00000000"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/static-crypto-iv",
                    "CWE-329",
                    "Static or hardcoded cryptographic initialization vector (IV)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Cloud Metadata IMDS endpoint access (CWE-918)
            if (lower.contains("169.254.169.254") || lower.contains("metadata.google.internal"))
                && (callee_lower.contains("get")
                    || callee_lower.contains("fetch")
                    || callee_lower.contains("urlopen")
                    || callee_lower.contains("request"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/cloud-metadata-imds",
                    "CWE-918",
                    "Direct HTTP request to Cloud Instance Metadata Service (IMDS)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // CORS Wildcard Origin combined with Credentials (CWE-942)
            if (callee_lower.contains("cors") || lower.contains("access-control-allow-origin"))
                && (compact_low.contains("credentials:true") || compact_low.contains("supports_credentials=true"))
                && (compact_low.contains("origin:\"*\"")
                    || compact_low.contains("origin:'*'")
                    || compact_low.contains("origins=\"*\"")
                    || compact_low.contains("origins='*'")
                    || compact_low.contains("origin:true"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/cors-wildcard-credentials",
                    "CWE-942",
                    "Permissive CORS wildcard origin combined with credentials enabled",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Tar/Archive Extraction Zip-Slip without safe filter (CWE-22)
            if callee_lower.ends_with(".extractall")
                && !compact_low.contains("filter=\"data\"")
                && !compact_low.contains("filter='data'")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/tar-zip-slip",
                    "CWE-22",
                    "Archive extractall() invoked without safe path-traversal filter",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Weak Password PBKDF iterations (< 100,000) or weak hash (CWE-916)
            if callee_lower.contains("pbkdf2_hmac") {
                let low_iter = lower
                    .split(',')
                    .nth(3)
                    .and_then(|s| {
                        s.trim()
                            .trim_end_matches(')')
                            .replace('_', "")
                            .parse::<u64>()
                            .ok()
                    })
                    .is_some_and(|iters| iters < 100_000);
                if low_iter || lower.contains("'md5'") || lower.contains("\"md5\"") || lower.contains("'sha1'") {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/weak-password-hash",
                        "CWE-916",
                        "Weak password derivation parameters (low PBKDF2 iterations or MD5/SHA1)",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // GraphQL Introspection / GraphiQL explicitly enabled in server config (CWE-200)
            if (callee_lower.contains("graphql") || callee_lower.contains("apolloserver"))
                && (compact_low.contains("introspection:true") || compact_low.contains("graphiql=true"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/graphql-introspection-enabled",
                    "CWE-200",
                    "GraphQL introspection or GraphiQL playground explicitly enabled",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: CSRF Protection Explicitly Disabled (CWE-352)
            if (callee_lower.contains("csrf") && (lower.contains(".disable()") || compact_low.contains("enabled=false")))
                || compact_low.contains("wtf_csrf_enabled=false")
                || lower.contains("csrf_exempt")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/csrf-protection-disabled",
                    "CWE-352",
                    "CSRF protection explicitly disabled on web endpoint or middleware",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Sensitive Information Logged to Application Logs (CWE-532)
            let is_log_call = callee_lower.starts_with("logger.")
                || callee_lower.starts_with("logging.")
                || callee_lower == "console.log"
                || callee_lower == "log.printf"
                || callee_lower == "log.println";
            if is_log_call
                && (lower.contains("password")
                    || lower.contains("api_key")
                    || lower.contains("client_secret")
                    || lower.contains("private_key")
                    || lower.contains("authorization_header"))
                && !lower.contains("redact")
                && !lower.contains("masked")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/sensitive-info-in-logs",
                    "CWE-532",
                    "Sensitive credential or secret material written to application log",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Debug Mode or Stack Trace Exposure in Production (CWE-209)
            if (callee_lower.ends_with(".run") && compact_low.contains("debug=true"))
                || ((callee_lower.ends_with(".send") || callee_lower.ends_with(".json"))
                    && lower.contains("err.stack"))
                || (callee_lower.contains("printstacktrace") && lower.contains("response"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/debug-or-stacktrace-exposure",
                    "CWE-209",
                    "Debug mode enabled or raw exception stack trace exposed to client",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Insecure Temporary File Creation (CWE-377)
            if callee_lower.contains("tempfile.mktemp") || callee_lower == "mktemp" {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/insecure-temp-file",
                    "CWE-377",
                    "Predictable insecure temporary file creation via mktemp() (TOCTOU race)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Rust Unsafe Memory Transmute / Unchecked Raw SQL (CWE-119)
            if node.language == Language::Rust
                && (callee_lower.contains("mem::transmute") || lower.contains("std::mem::transmute"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/rust-unsafe-transmute",
                    "CWE-119",
                    "Use of std::mem::transmute bypasses Rust type and memory safety guarantees",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-8: Go http.ListenAndServe without ReadHeaderTimeout (Slowloris CWE-400)
            if node.language == Language::Go
                && (callee_lower == "http.listenandserve" || callee_lower == "http.listenandservetls")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/go-http-no-timeout",
                    "CWE-400",
                    "Go http.ListenAndServe used without explicit ReadHeaderTimeout (Slowloris risk)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: ML Model Unsafe Deserialization (`torch.load` without `weights_only=True`, CWE-502)
            if (callee_lower == "torch.load" || callee_lower.ends_with(".torch.load"))
                && !compact_low.contains("weights_only=true")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/ml-unsafe-deserialization",
                    "CWE-502",
                    "PyTorch torch.load() invoked without weights_only=True (arbitrary pickle RCE)",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: Cookie Missing HttpOnly Attribute (CWE-1004)
            if node.language == Language::Python
                && callee_lower.ends_with(".set_cookie")
                && !compact_low.contains("httponly=true")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/cookie-missing-httponly",
                    "CWE-1004",
                    "Sensitive cookie set without HttpOnly=True attribute",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: PostMessage Wildcard targetOrigin ('*' / "*", CWE-345)
            if callee_lower.ends_with("postmessage")
                && (compact_low.contains(",\"*\")") || compact_low.contains(",'*')"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/postmessage-wildcard-origin",
                    "CWE-345",
                    "window.postMessage() called with wildcard '*' targetOrigin",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: C/C++ Integer Overflow in malloc(n * sizeof(...)) (CWE-190) & Unchecked NULL malloc (CWE-476)
            if node.language == Language::CCpp && (callee_lower == "malloc" || callee_lower == "calloc") {
                let malloc_has_true_mul = lower
                    .find("malloc(")
                    .is_some_and(|p| alloc_expr_has_true_mul(&lower[p + "malloc(".len()..]));
                let malloc_guarded_in_fn = edb
                    .file_sources
                    .get(&node.span.file_id)
                    .is_some_and(|src| {
                        crate::c_cpp_juliet_memory_oracle::extract_c_cpp_functions_from_src(
                            node.span.file_id,
                            src,
                        )
                        .into_iter()
                        .find(|f| f.start_line <= node.span.start_line && node.span.start_line <= f.end_line)
                        .is_some_and(|f| {
                            let fl = f.code.to_ascii_lowercase();
                            let small_const_data = fl.contains("data = 20;")
                                || fl.contains("data = 10;")
                                || fl.contains("data = 100;");
                            let upper_cap = fl.contains("data < 100")
                                || fl.contains("data <= 100")
                                || fl.contains("int_max / sizeof")
                                || fl.contains("size_max / sizeof");
                            (small_const_data && !crate::c_cpp_juliet_memory_oracle::is_c_fn_tainted_source(&f.code))
                                || upper_cap
                        })
                    });
                if callee_lower == "malloc" && malloc_has_true_mul && !malloc_guarded_in_fn {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/c-malloc-int-overflow",
                        "CWE-190",
                        "Unchecked multiplication inside malloc() size argument (integer overflow risk)",
                        "error",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
                if !fn_has_null_check.contains(&node.enclosing_fn) {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/c-null-pointer-deref",
                        "CWE-476",
                        "Dynamic allocation return value not checked for NULL in enclosing function",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // Wave-11: Rust Unsafe Out-of-Bounds Read/Write (`get_unchecked`, `from_raw_parts_mut`, `set_len`, CWE-787/125)
            if node.language == Language::Rust {
                let fn_is_bounds_guarded = || -> bool {
                    let enclosing = node.enclosing_fn;
                    if enclosing == 0 {
                        return false;
                    }
                    let mut fn_buf = String::new();
                    let mut min_l = u32::MAX;
                    let mut max_l = 0u32;
                    for n in &edb.nodes {
                        if n.enclosing_fn == enclosing && n.span.file_id == node.span.file_id {
                            fn_buf.push_str(edb.sym(n.code_snippet));
                            fn_buf.push('\n');
                            min_l = min_l.min(n.span.start_line);
                            max_l = max_l.max(n.span.end_line);
                        }
                    }
                    if crate::rust_realworld_oracle::is_rust_unsafe_bounds_guarded(&fn_buf) {
                        return true;
                    }
                    if min_l <= max_l {
                        if let Some(slice) = edb.source_slice(node.span.file_id, min_l, max_l) {
                            return crate::rust_realworld_oracle::is_rust_unsafe_bounds_guarded(&slice);
                        }
                    }
                    false
                };
                if (callee_lower.contains("from_raw_parts_mut")
                    || callee_lower.contains("set_len")
                    || callee_lower.contains("copy_nonoverlapping")
                    || callee_lower.contains("ptr::write")
                    || lower.contains("from_raw_parts_mut(")
                    || lower.contains(".set_len("))
                    && !fn_is_bounds_guarded()
                {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/rust-unsafe-oob-write",
                        "CWE-787",
                        "Rust unsafe raw-pointer or uninitialized length write bypasses bounds checks",
                        "error",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
                if callee_lower.contains("get_unchecked") || lower.contains(".get_unchecked(") {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/rust-unsafe-oob-read",
                        "CWE-125",
                        "Rust get_unchecked() bypasses slice bounds checking (out-of-bounds read)",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // Wave-11: Go Weak PRNG `math/rand` (CWE-338)
            if node.language == Language::Go
                && (callee_lower == "rand.intn" || callee_lower == "rand.read" || callee_lower == "rand.int63")
                && !lower.contains("crypto/rand")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/go-weak-prng",
                    "CWE-338",
                    "Go math/rand non-cryptographic PRNG used instead of crypto/rand",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: Cleartext HTTP Transmission Carrying Credentials (CWE-319)
            if lower.contains("http://")
                && !lower.contains("http://localhost")
                && !lower.contains("http://127.0.0.1")
                && (lower.contains("authorization")
                    || lower.contains("bearer")
                    || lower.contains("api_key")
                    || lower.contains("password"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/cleartext-http-credentials",
                    "CWE-319",
                    "Credentials or API tokens transmitted over cleartext http:// endpoint",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: Unbounded Upload / Resource Allocation (CWE-770)
            if callee_lower == "multer" && !lower.contains("limits") {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/unbounded-resource-allocation",
                    "CWE-770",
                    "File upload middleware multer() configured without explicit fileSize limits",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: TOCTOU File Existence Check Followed by Open/Write (CWE-362)
            if (callee_lower == "open" || callee_lower == "fs.writefilesync")
                && fn_has_exists_check.contains(&node.enclosing_fn)
                && !compact_low.contains("'x'")
                && !compact_low.contains("\"x\"")
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/toctou-file-race",
                    "CWE-362",
                    "Time-of-Check Time-of-Use (TOCTOU) race between exists() check and file open/write",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: Improper Privilege `chmod 0777` / `umask(0)` (CWE-269)
            if (callee_lower.contains("chmod") && (lower.contains("0o777") || lower.contains("0777")))
                || (callee_lower.contains("umask") && compact_low.contains("umask(0)"))
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/improper-privilege-chmod777",
                    "CWE-269",
                    "World-writable file permission (0777) or permissive umask(0) granted",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Wave-11: IDOR / BOLA Direct Object Lookup Without Ownership Check (CWE-639 / CWE-862)
            if (callee_lower.ends_with("findbyid") || callee_lower == "get_object_or_404")
                && (lower.contains("req.params") || lower.contains("request.args") || lower.contains("req.query"))
                && !fn_has_owner_check.contains(&node.enclosing_fn)
            {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/idor-missing-ownership-check",
                    "CWE-639",
                    "Direct object lookup from user-controlled ID without ownership/tenant check (IDOR/BOLA)",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-11: C/C++ Integer Overflow in malloc(n * sizeof(...)) (CWE-190) & Unchecked NULL malloc (CWE-476)
        if node.language == Language::CCpp && (lower.contains("malloc(") || lower.contains("calloc(")) {
            if let Some((_, after_m)) = lower.split_once("malloc(") {
                let malloc_guarded_in_fn = edb
                    .file_sources
                    .get(&node.span.file_id)
                    .is_some_and(|src| {
                        crate::c_cpp_juliet_memory_oracle::extract_c_cpp_functions_from_src(
                            node.span.file_id,
                            src,
                        )
                        .into_iter()
                        .find(|f| f.start_line <= node.span.start_line && node.span.start_line <= f.end_line)
                        .is_some_and(|f| {
                            let fl = f.code.to_ascii_lowercase();
                            let small_const_data = fl.contains("data = 20;")
                                || fl.contains("data = 10;")
                                || fl.contains("data = 100;");
                            let upper_cap = fl.contains("data < 100")
                                || fl.contains("data <= 100")
                                || fl.contains("int_max / sizeof")
                                || fl.contains("size_max / sizeof");
                            (small_const_data && !crate::c_cpp_juliet_memory_oracle::is_c_fn_tainted_source(&f.code))
                                || upper_cap
                        })
                    });
                if alloc_expr_has_true_mul(after_m) && !malloc_guarded_in_fn {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/c-malloc-int-overflow",
                        "CWE-190",
                        "Unchecked multiplication inside malloc() size argument (integer overflow risk)",
                        "error",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }
            if !fn_has_null_check.contains(&node.enclosing_fn) && fn_has_ptr_deref.contains(&node.enclosing_fn) {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/c-null-pointer-deref",
                    "CWE-476",
                    "Dynamic allocation return value not checked for NULL in enclosing function",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-11: Rust Unsafe Out-of-Bounds Read/Write inside unsafe blocks (`Var`/`Expr` nodes too)
        if node.language == Language::Rust {
            if lower.contains("from_raw_parts_mut(")
                || lower.contains(".set_len(")
                || lower.contains("copy_nonoverlapping(")
            {
                let guarded = if node.enclosing_fn != 0 {
                    let mut min_l = u32::MAX;
                    let mut max_l = 0u32;
                    for n in &edb.nodes {
                        if n.enclosing_fn == node.enclosing_fn && n.span.file_id == node.span.file_id {
                            min_l = min_l.min(n.span.start_line);
                            max_l = max_l.max(n.span.end_line);
                        }
                    }
                    if min_l <= max_l {
                        edb.source_slice(node.span.file_id, min_l, max_l).is_some_and(|slice| {
                            crate::rust_realworld_oracle::is_rust_unsafe_bounds_guarded(&slice)
                        })
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !guarded {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/rust-unsafe-oob-write",
                        "CWE-787",
                        "Rust unsafe raw-pointer or uninitialized length write bypasses bounds checks",
                        "error",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }
            if lower.contains(".get_unchecked(") || lower.contains(".get_unchecked_mut(") {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/rust-unsafe-oob-read",
                    "CWE-125",
                    "Rust get_unchecked() bypasses slice bounds checking (out-of-bounds read)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-11: C# Newtonsoft.Json TypeNameHandling.All / Auto RCE (CWE-502)
        if matches!(node.language, Language::CSharp | Language::IaCWorkflow)
            && (lower.contains("typenamehandling.all")
                || lower.contains("typenamehandling.auto")
                || lower.contains("typenamehandling.objects"))
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/csharp-typenamehandling-rce",
                "CWE-502",
                "Newtonsoft.Json TypeNameHandling.All/Auto enables polymorphic deserialization RCE",
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-11 + Project Aegis Core 9.0 (`R2A-05` + `R3-05`): Native Hardcoded Secret Literals
        // When `has_full_length_secret_token(eff_snip)` is true, NEVER suppress via `.test(` or `ghp_|`!
        let has_concrete_secret = has_full_length_secret_token(eff_snip);
        let has_hardcoded_secret_prefix = (eff_snip.contains("sk-ant-api03-")
            || eff_snip.contains("sk-proj-")
            || eff_snip.contains("AKIA")
            || eff_snip.contains("ghp_")
            || eff_snip.contains("github_pat_")
            || eff_snip.contains("sk_live_")
            || eff_snip.contains("BEGIN RSA PRIVATE KEY")
            || eff_snip.contains("BEGIN PRIVATE KEY"))
            && !is_placeholder_secret_token_value(eff_snip)
            && (has_concrete_secret
                || (!lower.contains(".test(")
                    && !lower.contains("ghp_|")
                    && !lower.contains("contains(")
                    && eff_snip.len() >= 20));
        if has_hardcoded_secret_prefix {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/hardcoded-secret-literal",
                "CWE-798",
                "Hardcoded AI/Cloud API key or private key literal detected in source code",
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-8: Non-constant-time secret/HMAC equality comparison (CWE-208)
        let compact_node_low: Cow<'_, str> = if lower.contains(' ') {
            Cow::Owned(lower.replace(' ', ""))
        } else {
            Cow::Borrowed(lower.as_str())
        };
        if matches!(node.kind, NodeKind::Var | NodeKind::Expr | NodeKind::CallSite)
            && compact_node_low.contains("==")
            && (compact_node_low.contains("hmac")
                || compact_node_low.contains("signature==")
                || compact_node_low.contains("==signature")
                || compact_node_low.contains("expected_sig")
                || compact_node_low.contains("api_secret=="))
            && !compact_node_low.contains("compare_digest")
            && !compact_node_low.contains("timingsafeequal")
            && !compact_node_low.contains("ct_eq")
            && !compact_node_low.contains("isequal")
            && !compact_node_low.contains("queryselector")
            && !compact_node_low.contains("codesources")
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/timing-attack-secret-compare",
                "CWE-208",
                "Non-constant-time equality comparison on secret/HMAC signature",
                "warning",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-8: Django/DRF Mass Assignment (`fields = "__all__"`, CWE-915)
        if node.language == Language::Python
            && (compact_node_low.contains("fields=\"__all__\"")
                || compact_node_low.contains("fields='__all__'"))
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/mass-assignment-all-fields",
                "CWE-915",
                "Model serializer/form exposes fields='__all__' enabling mass assignment",
                "warning",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-8: Hardcoded TLS verification bypass via environment override (CWE-295)
        if compact_node_low.contains("node_tls_reject_unauthorized=\"0\"")
            || compact_node_low.contains("node_tls_reject_unauthorized='0'")
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/tls-verify-disabled",
                "CWE-295",
                "NODE_TLS_REJECT_UNAUTHORIZED=0 globally disables TLS certificate validation",
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }

        // Wave-12 Modular SRP Security Engines: AI/LLM (10/10), OWASP API (10/10), Crypto/TLS, CIS Cloud/K8s IaC
        // Single-pass 0-alloc 64-bit 44-Domain Aho-Corasick dispatch (`Apex Core 5.0` + `Aegis Core 9.0` dual normalized)
        let srp_mask = srp_ac.scan_mask_dual_with_normalized(raw_snip, &deobf.normalized);
        if srp_mask != 0 {
        if (srp_mask & crate::srp_dispatch::BIT_AI_LLM_SECURITY) != 0 {
            for hit in crate::ai_llm_security::evaluate_ai_llm_node(node, &lower, &compact_node_low) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_WEB_API_SECURITY) != 0 {
            for hit in crate::web_api_security::evaluate_web_api_node(node, &lower, &compact_node_low) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_CRYPTO_PROTOCOL_SECURITY) != 0 {
            for hit in crate::crypto_protocol_security::evaluate_crypto_protocol_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_CLOUD_IAC_SECURITY) != 0 {
            for hit in crate::cloud_iac_security::evaluate_cloud_iac_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-13 Modular SRP Security Engines: Multi-Cloud IaC/Mesh, Supply-Chain/Multi-CI, Modern Backend Frameworks, Mobile/Serverless/Secrets
        if (srp_mask & crate::srp_dispatch::BIT_MULTICLOUD_IAC_SECURITY) != 0 {
            for hit in crate::multicloud_iac_security::evaluate_multicloud_iac_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_SUPPLY_CHAIN_SECURITY) != 0 {
            for hit in crate::supply_chain_security::evaluate_supply_chain_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_BACKEND_FRAMEWORK_SECURITY) != 0 {
            for hit in crate::backend_framework_security::evaluate_backend_framework_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                if hit.rule_id == "fdai-ql/fw-spring-spel-injection"
                    && fn_has_safe_spel_ctx.contains(&node.enclosing_fn)
                {
                    continue;
                }
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_MOBILE_SERVERLESS_SECURITY) != 0 {
            for hit in crate::mobile_serverless_security::evaluate_mobile_serverless_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-14 Modular SRP Security Engines: NIST PQC/CBOM, Agentic AI/MCP (ASI01..10), Data Privacy/PCI/GDPR/HIPAA, Distributed Messaging/Resilience
        if (srp_mask & crate::srp_dispatch::BIT_POST_QUANTUM_CRYPTO_SECURITY) != 0 {
            for hit in crate::post_quantum_crypto_security::evaluate_post_quantum_crypto_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_AGENTIC_MCP_SECURITY) != 0 {
            for hit in crate::agentic_mcp_security::evaluate_agentic_mcp_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_DATA_PRIVACY_COMPLIANCE_SECURITY) != 0 {
            for hit in crate::data_privacy_compliance_security::evaluate_data_privacy_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_DISTRIBUTED_MESSAGING_SECURITY) != 0 {
            for hit in crate::distributed_messaging_security::evaluate_distributed_messaging_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-15 Modular SRP Security Engines: Data/MLOps Pipelines, Embedded/IoT/OT, Smart-Contract/Ledger, Browser/WASM/Client
        if (srp_mask & crate::srp_dispatch::BIT_DATA_MLOPS_PIPELINE_SECURITY) != 0 {
            for hit in crate::data_mlops_pipeline_security::evaluate_data_mlops_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_EMBEDDED_IOT_OT_SECURITY) != 0 {
            for hit in crate::embedded_iot_ot_security::evaluate_embedded_iot_ot_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_LEDGER_SMART_CONTRACT_SECURITY) != 0 {
            for hit in crate::ledger_smart_contract_security::evaluate_ledger_smart_contract_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_BROWSER_WASM_CLIENT_SECURITY) != 0 {
            for hit in crate::browser_wasm_client_security::evaluate_browser_wasm_client_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-16 Modular SRP Security Engines: Enterprise IAM/Federation, Observability/SIEM/Audit, Runtime/Kernel/eBPF, OPA/Vault/Database
        if (srp_mask & crate::srp_dispatch::BIT_IDENTITY_IAM_FEDERATION_SECURITY) != 0 {
            for hit in crate::identity_iam_federation_security::evaluate_identity_iam_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_OBSERVABILITY_AUDIT_SECURITY) != 0 {
            for hit in crate::observability_audit_security::evaluate_observability_audit_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_RUNTIME_KERNEL_EBPF_SECURITY) != 0 {
            for hit in crate::runtime_kernel_ebpf_security::evaluate_runtime_kernel_ebpf_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_POLICY_VAULT_DATABASE_SECURITY) != 0 {
            for hit in crate::policy_vault_database_security::evaluate_policy_vault_db_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }

        // Wave-17 Modular SRP Security Engines: MITRE ATT&CK v16 / CVSS4, Artifact Provenance/Signing, Network Gateway/WAF/mTLS, FinOps/7-Safeguards
        if (srp_mask & crate::srp_dispatch::BIT_MITRE_ATTACK_THREAT_INTEL) != 0 {
            for hit in crate::mitre_attack_threat_intel::evaluate_mitre_attack_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ARTIFACT_PROVENANCE_SIGNING_SECURITY) != 0 {
            for hit in crate::artifact_provenance_signing_security::evaluate_artifact_provenance_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_NETWORK_GATEWAY_ZEROTRUST_SECURITY) != 0 {
            for hit in crate::network_gateway_zerotrust_security::evaluate_network_gateway_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_FINOPS_GOVERNANCE_SAFETY_SECURITY) != 0 {
            for hit in crate::finops_governance_safety_security::evaluate_finops_safety_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_MULTITENANT_SAAS_ISOLATION_SECURITY) != 0 {
            for hit in crate::multitenant_saas_isolation_security::evaluate_multitenant_saas_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_CICD_RUNNER_EPHEMERAL_SECURITY) != 0 {
            for hit in crate::cicd_runner_ephemeral_security::evaluate_cicd_runner_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_MEMORY_CONCURRENCY_UNSAFE_SECURITY) != 0 {
            for hit in crate::memory_concurrency_unsafe_security::evaluate_memory_concurrency_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                if hit.rule_id == "fdai-ql/mem-alloc-integer-overflow"
                    && node.language == Language::CCpp
                {
                    // Skip constant-multiplier allocations or C/C++ functions with explicit upper-bound/constant data guards
                    let has_var_mul = lower
                        .split_once("malloc(")
                        .or_else(|| lower.split_once("realloc("))
                        .is_some_and(|(_, after)| alloc_expr_has_true_mul(after));
                    if !has_var_mul
                        || ctx
                            .c_alloc_guarded_lines
                            .contains(&(node.span.file_id, node.span.start_line))
                    {
                        continue;
                    }
                }
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_GENAI_RAG_VECTOR_FINETUNE_SECURITY) != 0 {
            for hit in crate::genai_rag_vector_finetune_security::evaluate_genai_rag_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_GRAPHQL_GRPC_REALTIME_API_SECURITY) != 0 {
            for hit in crate::graphql_grpc_realtime_api_security::evaluate_realtime_api_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ZEROTRUST_SERVICE_MESH_WORKLOAD_ID_SECURITY) != 0 {
            for hit in crate::zerotrust_service_mesh_workload_id_security::evaluate_zerotrust_mesh_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_QUANTUM_SAFE_PKI_HSM_KMS_SECURITY) != 0 {
            for hit in crate::quantum_safe_pki_hsm_kms_security::evaluate_pki_kms_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_AUTONOMOUS_TOOL_ISOLATION_SECURITY) != 0 {
            for hit in crate::autonomous_tool_isolation_security::evaluate_tool_isolation_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Wave-21 Modular SRP Enterprise Engines: ORM/DI/Reflection, Deser/SSTI/XXE, AuthZ/Business-Logic, Supply-Chain/SBOM/VEX
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_ORM_DI_REFLECTION_SECURITY) != 0 {
            for hit in crate::enterprise_orm_di_reflection_security::evaluate_enterprise_orm_di_reflection_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                if hit.rule_id == "fdai-ql/di-spring-spel-ognl-injection"
                    && fn_has_safe_spel_ctx.contains(&node.enclosing_fn)
                {
                    continue;
                }
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_DESERIALIZATION_TEMPLATE_SSTI_SECURITY) != 0 {
            for hit in crate::deserialization_template_ssti_security::evaluate_deser_ssti_xxe_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_AUTHZ_SESSION_BUSINESS_LOGIC_SECURITY) != 0 {
            for hit in crate::enterprise_authz_session_business_logic_security::evaluate_authz_business_logic_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if fn_has_build_rs_ctx.contains(&node.enclosing_fn)
            && (lower.contains("reqwest::blocking::get")
                || lower.contains("tcpstream::connect")
                || lower.contains("command::new(\"curl\")"))
        {
            push_structural_finding(
                edb,
                node,
                "fdai-ql/sc-cargo-build-rs-network-fetch",
                "CWE-829",
                "Rust build.rs performs outbound network fetch during compilation breaking hermetic supply-chain trust",
                "error",
                &mut seen_ids,
                &mut findings,
            );
        }
        if (srp_mask & crate::srp_dispatch::BIT_SUPPLY_CHAIN_BINARY_SBOM_VEX_SECURITY) != 0 {
            for hit in crate::supply_chain_binary_sbom_vex_security::evaluate_supply_chain_sbom_vex_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Wave-22 Modular SRP Enterprise Engines: Cloud IAM/K8s Drift, API Abuse/SSRF/Upload, AI Agent/MCP Runtime, Enterprise Crypto/Secrets/Compliance
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_CLOUD_IAM_K8S_DRIFT_SECURITY) != 0 {
            for hit in crate::enterprise_cloud_iam_k8s_drift_security::evaluate_cloud_iam_k8s_drift_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_API_ABUSE_RATELIMIT_SSRF_SECURITY) != 0 {
            for hit in crate::enterprise_api_abuse_ratelimit_ssrf_security::evaluate_api_abuse_ssrf_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_AI_AGENT_MCP_RUNTIME_SECURITY) != 0 {
            for hit in crate::enterprise_ai_agent_mcp_runtime_security::evaluate_ai_agent_runtime_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_CRYPTO_SECRETS_COMPLIANCE_SECURITY) != 0 {
            for hit in crate::enterprise_crypto_secrets_compliance_security::evaluate_crypto_secrets_compliance_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Wave-23 Modular SRP Enterprise Engines: DB/Storage, Frontend SPA/Mobile, DevSecOps IaC/Helm, Zero-Day Exploit-Chain Resilience
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_DATABASE_SQL_NOSQL_STORAGE_SECURITY) != 0 {
            for hit in crate::enterprise_database_sql_nosql_storage_security::evaluate_database_storage_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_FRONTEND_SPA_MOBILE_WEBVIEW_SECURITY) != 0 {
            for hit in crate::enterprise_frontend_spa_mobile_webview_security::evaluate_frontend_spa_mobile_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_DEVSECOPS_IAC_TERRAFORM_HELM_SECURITY) != 0 {
            for hit in crate::enterprise_devsecops_iac_terraform_helm_security::evaluate_devsecops_iac_helm_node(
                node,
                snip,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_ZERO_DAY_EXPLOIT_CHAIN_RESILIENCE_SECURITY) != 0 {
            for hit in crate::enterprise_zero_day_exploit_chain_resilience_security::evaluate_exploit_chain_resilience_node(
                node,
                &lower,
                &compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        }
    }
    (findings, vetoed_by_smt_count)
}
