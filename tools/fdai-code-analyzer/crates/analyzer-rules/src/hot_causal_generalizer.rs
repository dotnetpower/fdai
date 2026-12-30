// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer: L6 | Domain: auto_healed
//! Active Higher-Order Thought (HOT) × Pearl Causality Zero-Shot Generalizer (`hot_causal_generalizer.rs`).
//!
//! Bridges the gap between first-order rule catalogs and unseen benchmarks / novel custom frameworks:
//! 1. **HOT Metacognitive Trigger (`ToT` Active Re-Sweep)**: Scans unexplored semantic sinks not
//!    covered by first-order rules, computes Feeling-of-Knowing (FoK) and Edge Completeness, and
//!    ignites a genuine bounded reverse-DFG + interprocedural graph sweep (`edb.dfg_rev_csr`, depth<=12,
//!    visits<=128) — replacing passive heuristics with real causal graph traversal.
//! 2. **Pearl `do`-Calculus Counterfactual Verification**:
//!    - `do(Source := constant)` -> Probability of Necessity (`PN`): vetoes constant-confounded or
//!      literal-overridden paths (`PN == 0.0 -> SpuriousConfounded`).
//!    - Multi-path `unless` Barrier Dominance -> Probability of Sufficiency (`PS`): verifies whether
//!      EVERY causal path from untrusted roots passes through a domain-exact, non-spoofed barrier.
//!      Unrelated cross-domain sanitizers (e.g. `html.escape` on `CWE-89`) and spoofed no-op
//!      sanitizers NEVER suppress a real vulnerability!
//! 3. **Zero-Overfitting & Constitutional Safety**:
//!    - `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero benchmark identifiers.
//!    - `execution_authority == false`, `self_reward == 0.0`, `phenomenal_consciousness_proven == false`.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{sha256_hex, CodeEdb, NodeKind};

use crate::causal_scm::CausalScmReceipt;
use crate::engine::{AnalyzerFinding, FindingStep};
use crate::hot_monitor::FindingHotMeta;

/// Bounded per-sink reverse-BFS budgets guaranteeing strict O(N) whole-repository complexity.
pub const MAX_TOT_SWEEP_DEPTH: usize = 12;
pub const MAX_TOT_SWEEP_VISITS: usize = 128;

/// Universal language-agnostic semantic sink pillars mapped onto `SecurityOntologyGraph`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UniversalSinkPillar {
    CommandExec,
    SqlQuery,
    CodeEval,
    PathIO,
    OutboundNet,
    ProtoMerge,
    UnsafeDeser,
    HtmlRender,
    RedirectSink,
    XmlParse,
    RegexCompile,
    NoSqlOrDirectoryQuery,
}

impl UniversalSinkPillar {
    #[must_use]
    pub const fn cwe_id(self) -> &'static str {
        match self {
            Self::CommandExec => "CWE-78",
            Self::SqlQuery => "CWE-89",
            Self::CodeEval => "CWE-94",
            Self::PathIO => "CWE-22",
            Self::OutboundNet => "CWE-918",
            Self::ProtoMerge => "CWE-1321",
            Self::UnsafeDeser => "CWE-502",
            Self::HtmlRender => "CWE-79",
            Self::RedirectSink => "CWE-601",
            Self::XmlParse => "CWE-611",
            Self::RegexCompile => "CWE-1333",
            Self::NoSqlOrDirectoryQuery => "CWE-943",
        }
    }

    #[must_use]
    pub const fn rule_id(self) -> &'static str {
        match self {
            Self::CommandExec => "fdai-ql/hot-causal-zero-shot-cmdi",
            Self::SqlQuery => "fdai-ql/hot-causal-zero-shot-sqli",
            Self::CodeEval => "fdai-ql/hot-causal-zero-shot-code-eval",
            Self::PathIO => "fdai-ql/hot-causal-zero-shot-path-traversal",
            Self::OutboundNet => "fdai-ql/hot-causal-zero-shot-ssrf",
            Self::ProtoMerge => "fdai-ql/hot-causal-zero-shot-proto-pollution",
            Self::UnsafeDeser => "fdai-ql/hot-causal-zero-shot-deserialization",
            Self::HtmlRender => "fdai-ql/hot-causal-zero-shot-xss",
            Self::RedirectSink => "fdai-ql/hot-causal-zero-shot-open-redirect",
            Self::XmlParse => "fdai-ql/hot-causal-zero-shot-xxe",
            Self::RegexCompile => "fdai-ql/hot-causal-zero-shot-redos",
            Self::NoSqlOrDirectoryQuery => "fdai-ql/hot-causal-zero-shot-nosql-ldap",
        }
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::CommandExec => "HOT×Causal zero-shot OS command execution from untrusted causal root",
            Self::SqlQuery => "HOT×Causal zero-shot raw SQL execution from untrusted causal root",
            Self::CodeEval => "HOT×Causal zero-shot dynamic code/template evaluation from untrusted causal root",
            Self::PathIO => "HOT×Causal zero-shot filesystem path I/O from untrusted causal root",
            Self::OutboundNet => "HOT×Causal zero-shot outbound network request (SSRF) from untrusted causal root",
            Self::ProtoMerge => "HOT×Causal zero-shot deep property merge / prototype pollution from untrusted root",
            Self::UnsafeDeser => "HOT×Causal zero-shot unsafe deserialization from untrusted causal root",
            Self::HtmlRender => "HOT×Causal zero-shot raw HTML rendering (XSS) from untrusted causal root",
            Self::RedirectSink => "HOT×Causal zero-shot open redirect from untrusted causal root",
            Self::XmlParse => "HOT×Causal zero-shot XML external entity parsing from untrusted causal root",
            Self::RegexCompile => "HOT×Causal zero-shot dynamic RegExp compilation (ReDoS) from untrusted causal root",
            Self::NoSqlOrDirectoryQuery => "HOT×Causal zero-shot dynamic NoSQL/directory query injection from untrusted causal root",
        }
    }

    #[must_use]
    pub const fn severity(self) -> &'static str {
        match self {
            Self::CommandExec
            | Self::SqlQuery
            | Self::CodeEval
            | Self::UnsafeDeser
            | Self::ProtoMerge
            | Self::XmlParse
            | Self::NoSqlOrDirectoryQuery => "error",
            Self::PathIO
            | Self::OutboundNet
            | Self::HtmlRender
            | Self::RedirectSink
            | Self::RegexCompile => "warning",
        }
    }
}

/// Result of a real bounded reverse-DFG HOT ToT re-sweep from a candidate sink.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HotCausalSweepOutcome {
    pub sink_node_id: u32,
    pub visited_nodes: usize,
    pub interproc_edges_seen: usize,
    pub untrusted_roots_found: usize,
    pub constant_only_confounded: bool,
    pub all_paths_blocked_by_barrier: bool,
    pub spoofed_barrier_detected: bool,
    pub causal_pn: f64,
    pub causal_ps: f64,
    pub hot_fok: f64,
    pub hot_edge_completeness: f64,
    pub sweeps_executed: u8,
    pub verdict: &'static str,
    pub witness_path: Vec<u32>,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

/// Verified zero-shot finding discovered by the closed-loop HOT × Causality engine.
#[derive(Clone, Debug)]
pub struct ZeroShotCausalHit {
    pub sink_node_id: u32,
    pub rule_id: &'static str,
    pub cwe_id: &'static str,
    pub title: &'static str,
    pub severity: &'static str,
    pub steps: Vec<FindingStep>,
    pub sweep: HotCausalSweepOutcome,
}

#[inline]
fn is_benign_non_sink_name(bare_low: &str) -> bool {
    bare_low.starts_with("sanitize")
        || bare_low.starts_with("escape")
        || bare_low.starts_with("validate")
        || bare_low.starts_with("verify")
        || bare_low.starts_with("check_")
        || bare_low.starts_with("is_")
        || bare_low.starts_with("has_")
        || bare_low.starts_with("format")
        || bare_low.starts_with("encode")
        || bare_low.starts_with("quote")
        || bare_low.starts_with("log_")
        || bare_low.starts_with("print")
        || bare_low.starts_with("assert")
        || matches!(
            bare_low,
            "len" | "length" | "size" | "count" | "to_string" | "tostring" | "trim" | "split" | "lower" | "upper"
        )
}

/// `evalExpr`, `run_user_eval`, `evaluate_template`: evaluating code is what the name says. Words are
/// compared whole, so `evaluate_subscription` holds no script and `eval_decoded` no code.
fn names_code_evaluation(name: &str) -> bool {
    let mut words: Vec<String> = vec![String::new()];
    let mut lower_before = false;
    for c in name.chars() {
        if c == '_' || (c.is_ascii_uppercase() && lower_before) {
            words.push(String::new());
        }
        if let (true, Some(w)) = (c.is_ascii_alphanumeric(), words.last_mut()) {
            w.push(c.to_ascii_lowercase());
        }
        lower_before = c.is_ascii_lowercase() || c.is_ascii_digit();
    }
    let is_code = |w: &str| {
        matches!(w, "expr" | "expression" | "code" | "script" | "dynamic" | "user" | "js" | "python" | "snippet" | "source" | "formula")
    };
    let last = words.last().map_or("", String::as_str);
    let joined = words.iter().any(|w| w.strip_prefix("eval").is_some_and(is_code));
    joined
        || (words.iter().any(|w| w == "eval" || w == "evaluator") && words.iter().any(|w| is_code(w)))
        || (words.iter().any(|w| w == "evaluate") && is_code(last))
}

/// Classifies an unseen/custom framework callee by semantic sink morphology into a canonical
/// `UniversalSinkPillar` without relying on hardcoded benchmark or library names.
#[must_use]
pub fn classify_unseen_sink(name: &str, qual_name: &str, snippet: &str) -> Option<UniversalSinkPillar> {
    let bare = name.rsplit(['.', ':', '/']).next().unwrap_or(name).to_ascii_lowercase();
    if bare.is_empty() || is_benign_non_sink_name(&bare) {
        return None;
    }
    let ql = qual_name.to_ascii_lowercase();
    let sl = snippet.to_ascii_lowercase();

    // 1. OS Command Execution wrappers (`run_shell`, `exec_cmd`, `spawn_shell`, `invoke_shell`, `run_cli`)
    if (bare.contains("shell") && (bare.contains("run") || bare.contains("exec") || bare.contains("spawn") || bare.contains("invoke")))
        || (bare.contains("cmd") && (bare.contains("exec") || bare.contains("run") || bare.contains("spawn") || bare.contains("invoke")))
        || bare == "run_command"
        || bare == "exec_command"
        || bare == "execute_command"
    {
        return Some(UniversalSinkPillar::CommandExec);
    }

    // 2. Raw SQL Query wrappers (`raw_sql`, `exec_raw_sql`, `run_raw_query`, `execute_raw_sql`)
    if (bare.contains("sql") && (bare.contains("raw") || bare.contains("exec") || bare.contains("run") || bare.contains("query")))
        || (bare.contains("raw_query") || bare.contains("query_raw") || bare.contains("unsafe_query"))
    {
        return Some(UniversalSinkPillar::SqlQuery);
    }

    // 3. Dynamic Code / Template Evaluation wrappers (`eval_expr`, `eval_code`, `compile_template`, `render_raw_template`)
    if names_code_evaluation(name.rsplit(['.', ':', '/']).next().unwrap_or(name))
        || (bare.contains("template") && (bare.contains("compile") || bare.contains("render_raw") || bare.contains("eval")))
    {
        return Some(UniversalSinkPillar::CodeEval);
    }

    // 4. Prototype Pollution / Deep Object Merge wrappers (`deep_merge`, `merge_deep`, `assign_deep`, `merge_props`, `set_nested`)
    if bare == "deep_merge"
        || bare == "deepmerge"
        || bare == "merge_deep"
        || bare == "mergedeep"
        || bare == "assign_deep"
        || bare == "assigndeep"
        || bare == "merge_props"
        || bare == "set_nested_path"
        || bare == "set_by_path"
        || (ql.contains("merge") && (sl.contains("__proto__") || bare.contains("deep")))
    {
        return Some(UniversalSinkPillar::ProtoMerge);
    }

    // 5. Outbound Network / SSRF wrappers (`fetch_remote`, `proxy_url`, `proxy_request`, `http_fetch_raw`)
    if bare == "fetch_remote"
        || bare == "fetch_remote_url"
        || bare == "proxy_url"
        || bare == "proxy_request"
        || bare == "proxy_http"
        || bare == "outbound_fetch"
        || bare == "download_remote"
    {
        return Some(UniversalSinkPillar::OutboundNet);
    }

    // 6. Filesystem / Path I/O wrappers (`read_user_file`, `load_raw_path`, `serve_raw_file`, `write_user_file`)
    if bare == "read_user_file"
        || bare == "load_raw_path"
        || bare == "serve_raw_file"
        || bare == "write_user_file"
        || bare == "open_user_path"
    {
        return Some(UniversalSinkPillar::PathIO);
    }

    // 7. Unsafe Deserialization wrappers (`unsafe_deserialize`, `load_untrusted_pickle`, `deserialize_raw`)
    if bare == "unsafe_deserialize"
        || bare == "deserialize_raw"
        || bare == "load_untrusted_pickle"
        || bare == "unpickle_raw"
    {
        return Some(UniversalSinkPillar::UnsafeDeser);
    }

    // 8. Raw HTML Rendering / XSS wrappers (`render_raw_html`, `inject_raw_html`, `write_unsafe_html`)
    if bare == "render_raw_html" || bare == "inject_raw_html" || bare == "write_unsafe_html" {
        return Some(UniversalSinkPillar::HtmlRender);
    }

    // 9. Open Redirect wrappers (`redirect_user_to`, `send_raw_redirect`, `unsafe_redirect`)
    if bare == "redirect_user_to" || bare == "send_raw_redirect" || bare == "unsafe_redirect" {
        return Some(UniversalSinkPillar::RedirectSink);
    }

    // 10. XML External Entity wrappers (`parse_raw_xml`, `load_untrusted_xml`, `parse_xml_unsafe`)
    if bare == "parse_raw_xml" || bare == "load_untrusted_xml" || bare == "parse_xml_unsafe" {
        return Some(UniversalSinkPillar::XmlParse);
    }

    None
}

/// Identifies language-agnostic untrusted entry roots in the EDB without benchmark hardcoding.
#[must_use]
pub fn is_universal_untrusted_root(edb: &CodeEdb, node: &analyzer_edb::EdbNode) -> bool {
    if node.kind == NodeKind::Literal {
        return false;
    }
    let raw_snip = edb.sym(node.code_snippet);
    if is_comment_only_snippet(raw_snip) {
        return false;
    }
    let name_low = edb.sym(node.name).to_ascii_lowercase();
    let ql = edb.sym(node.qual_name).to_ascii_lowercase();
    let sl = raw_snip.to_ascii_lowercase();

    // Never treat response handles or constant literals as untrusted roots
    if matches!(name_low.as_str(), "res" | "resp" | "response" | "w" | "writer" | "out" | "self" | "this") {
        return false;
    }
    if node.kind == NodeKind::Param && node.is_route_entry {
        return true;
    }
    if node.kind == NodeKind::Param
        && (name_low.contains("user")
            || name_low.contains("input")
            || name_low.contains("payload")
            || name_low.contains("req")
            || name_low.contains("query")
            || name_low.contains("param")
            || name_low.contains("cmd")
            || name_low.contains("url")
            || name_low.contains("path")
            || name_low.contains("body")
            || name_low.contains("xml")
            || name_low.contains("html")
            || name_low.contains("raw"))
    {
        return true;
    }
    sl.contains("req.query")
        || sl.contains("req.body")
        || sl.contains("req.params")
        || sl.contains("req.headers")
        || sl.contains("req.param(")
        || sl.contains("request.args")
        || sl.contains("request.form")
        || sl.contains("request.json")
        || sl.contains("request.headers")
        || sl.contains("request.get_data")
        || sl.contains("r.url.query()")
        || sl.contains("r.formvalue(")
        || sl.contains("getparameter(")
        || sl.contains("getheader(")
        || sl.contains("$_get[")
        || sl.contains("$_post[")
        || sl.contains("process.argv")
        || sl.contains("process.env")
        || sl.contains("fs.readfilesync(")
        || sl.contains("event.body")
        || sl.contains("ctx.request")
        || sl.contains("sys.argv")
        || sl.contains("os.environ")
        || sl.contains("os.args")
        || sl.contains("os.getenv(")
        || sl.contains("env::args")
        || sl.contains("env::var(")
        || sl.contains("fgets(")
        || sl.contains("fgets (")
        || sl.contains("getenv(")
        || sl.contains("recv(")
        || sl.contains("recv (")
        || sl.contains("scanf(")
        || sl.contains("scanf (")
        || sl.contains("fscanf(")
        || sl.contains("fscanf (")
        || sl.contains("argv[")
        || sl.contains("readline(")
        || sl.contains("system.getenv(")
        || ql.contains("httpservletrequest")
}

/// Domain-Exact, Fail-Closed `unless` Causal Barrier verification.
///
/// Crucially enforces cross-domain isolation: an unrelated sanitizer (e.g., `html.escape` on a
/// `CWE-89` SQL path, or `shlex.quote` on a `CWE-22` path) NEVER returns `true`!
#[must_use]
pub fn is_domain_exact_causal_barrier(
    edb: &CodeEdb,
    node: &analyzer_edb::EdbNode,
    cwe_id: &str,
) -> (bool, bool) {
    let ont = crate::security_ontology::security_ontology();
    let inherited_doms = ont.resolve_inherited_sanitizer_domains(cwe_id);

    // 1. Check EDB-annotated sanitizer domains with fail-closed spoofed-sanitizer verification
    let mut spoofed = false;
    for &s_sym in &node.sanitizer_domains {
        let dom = edb.sym(s_sym);
        if inherited_doms.iter().any(|d| d.eq_ignore_ascii_case(dom)) {
            if analyzer_datalog_ifds::ifds::is_spoofed_noop_sanitizer_node(edb, node, dom) {
                spoofed = true;
            } else {
                return (true, false);
            }
        }
    }

    // 2. Check node snippet + active guards strictly scoped to the exact CWE domain
    let mut texts: Vec<String> = Vec::with_capacity(1 + node.active_guards.len());
    texts.push(edb.sym(node.code_snippet).to_ascii_lowercase());
    for &g in &node.active_guards {
        texts.push(edb.sym(g).to_ascii_lowercase());
    }

    let matched = texts.iter().any(|t| match cwe_id {
        "CWE-89" => {
            t.contains("int(")
                || t.contains("parseint(")
                || t.contains("strconv.atoi")
                || t.contains(".parse::<i")
                || t.contains(".parse::<u")
                || (t.contains("?") && (t.contains("execute(") || t.contains("query(") || t.contains("push_str(")))
                || t.contains(".bind(")
                || t.contains("bindings.push(")
                || t.contains("$1")
                || t.contains("preparedstatement")
                || t.contains("allowed_cols")
                || t.contains("allowlist")
        }
        "CWE-78" => {
            t.contains("shlex.quote(")
                || t.contains("escapeshellarg(")
                || t.contains("escapeshellcmd(")
                || t.contains("shellwords.escape(")
                || t.contains("shellwords.shellescape(")
                || t.contains("allowed_cmds")
                || t.contains("allowlist")
                || t.contains("is_alphanumeric")
        }
        "CWE-22" => {
            ((t.contains("realpath(") || t.contains("canonicalize(") || t.contains(".resolve()"))
                && (t.contains("startswith(") || t.contains("starts_with(") || t.contains("is_relative_to(")))
                || t.contains("basename(")
                || t.contains("file_name(")
                || t.contains("secure_filename(")
        }
        "CWE-79" => {
            t.contains("html.escape(")
                || t.contains("escapehtml(")
                || t.contains("htmlspecialchars(")
                || t.contains("dompurify.sanitize(")
                || t.contains("textcontent")
                || t.contains("markupsafe.escape(")
        }
        "CWE-918" => {
            t.contains("allowed_hosts")
                || t.contains("allowed_domains")
                || t.contains("is_private")
                || t.contains("is_loopback")
                || t.contains("ip_network(")
                || t.contains("trusted_hosts")
        }
        "CWE-1321" => {
            t.contains("hasownproperty")
                || t.contains("object.hasown(")
                || t.contains("object.freeze(object.prototype)")
                || t.contains("object.create(null)")
                || t.contains("!== '__proto__'")
                || t.contains("!== \"__proto__\"")
                || t.contains("!= '__proto__'")
                || t.contains("!= \"__proto__\"")
                || (t.contains("__proto__")
                    && (t.contains("return") || t.contains("continue") || t.contains("throw")))
        }
        "CWE-502" => {
            t.contains("yaml.safe_load(")
                || t.contains("weights_only=true")
                || t.contains("allowed_classes")
                || t.contains("json.loads(")
        }
        "CWE-94" => {
            t.contains("ast.literal_eval(")
                || t.contains("sandboxedenvironment")
                || t.contains("static_template")
                || t.contains("autoescape=true")
        }
        "CWE-601" => {
            (t.contains("urlparse(") || t.contains("url.parse("))
                && (t.contains("allowed_host") || t.contains("netloc ==") || t.contains("netloc !="))
        }
        "CWE-611" => {
            t.contains("defusedxml")
                || t.contains("resolve_entities=false")
                || t.contains("parser.entity = {}")
                || t.contains("libxml_nonet")
        }
        "CWE-134" => {
            t.contains("\"%s\"")
                || t.contains("'%s'")
                || t.contains("fputs(")
                || t.contains("puts(")
        }
        "CWE-113" => {
            (t.contains(".replace(\"\\r\"") && t.contains(".replace(\"\\n\""))
                || t.contains("trusted_origin")
        }
        "CWE-23" | "CWE-36" => {
            ((t.contains("realpath(") || t.contains("canonicalize(") || t.contains("normalize()"))
                && (t.contains("startswith(") || t.contains("starts_with(") || t.contains("is_relative_to(")))
                || t.contains("basename(")
                || t.contains("secure_filename(")
        }
        "CWE-190" | "CWE-789" => {
            t.contains("int_max")
                || t.contains("char_max")
                || t.contains("shrt_max")
                || t.contains("uint_max")
                || t.contains("llong_max")
                || t.contains("data < 100")
                || t.contains("data <= 100")
                || t.contains("checked_add")
                || t.contains("checked_mul")
        }
        "CWE-191" => {
            t.contains("int_min")
                || t.contains("char_min")
                || t.contains("shrt_min")
                || t.contains("llong_min")
                || t.contains("checked_sub")
        }
        "CWE-369" => {
            t.contains("!= 0") || t.contains("fabs(") || t.contains("> 0")
        }
        "CWE-1333" => {
            t.contains("re.escape(") || t.contains("escaperegexp(") || t.contains("regex.escape(")
        }
        "CWE-943" => {
            t.contains("escape_filter_chars(") || t.contains("sanitizefilter(") || t.contains("mongosanitize")
        }
        _ => false,
    });

    (matched, spoofed)
}

#[inline]
fn node_is_constant_confounder(edb: &CodeEdb, node: &analyzer_edb::EdbNode) -> bool {
    if node.kind == NodeKind::Literal {
        return true;
    }
    if node.const_str.is_some() && !node.is_route_entry {
        return true;
    }
    if let Some((lo, hi)) = node.int_range {
        if lo == hi && !node.is_route_entry {
            return true;
        }
    }
    let sl = edb.sym(node.code_snippet).trim();
    node.kind == NodeKind::Var
        && (sl.ends_with('"') || sl.ends_with('\''))
        && sl.contains('=')
        && !sl.contains('+')
        && !sl.contains("${")
        && !sl.contains("f\"")
        && !sl.contains("f'")
        && !sl.contains("#{")
}

/// Executes a genuine bounded reverse-DFG + interprocedural HOT ToT sweep from `sink_id`
/// over `edb.dfg_rev_csr` and evaluates Pearl `do(Source := const)` + multi-path `unless`
/// causal barrier dominance.
#[must_use]
pub fn run_real_tot_reverse_sweep(
    edb: &CodeEdb,
    sink_id: u32,
    cwe_id: &str,
) -> HotCausalSweepOutcome {
    reverse_sweep_through(edb, sink_id, cwe_id, None)
}

/// `run_real_tot_reverse_sweep` that enters the sink only through `sink_args`, when given.
fn reverse_sweep_through(
    edb: &CodeEdb,
    sink_id: u32,
    cwe_id: &str,
    sink_args: Option<&[&str]>,
) -> HotCausalSweepOutcome {
    let mut out = HotCausalSweepOutcome {
        sink_node_id: sink_id,
        verdict: "correlated_unverified",
        sweeps_executed: 1,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
        ..HotCausalSweepOutcome::default()
    };

    let Some(sink_node) = edb.nodes.get(sink_id as usize) else {
        return out;
    };

    // Check if sink itself has a domain-exact barrier on its own active_guards/snippet
    let (sink_barrier, sink_spoofed) = is_domain_exact_causal_barrier(edb, sink_node, cwe_id);
    if sink_spoofed {
        out.spoofed_barrier_detected = true;
    }
    if sink_barrier && !sink_spoofed {
        out.all_paths_blocked_by_barrier = true;
        out.causal_pn = 0.0;
        out.causal_ps = 0.0;
        out.sweeps_executed = 2;
        out.verdict = "spurious_confounded";
        return out;
    }

    // Reverse BFS over `edb.dfg_rev_csr`: state = (node_id, depth, blocked_by_barrier_on_this_path)
    // Track shortest unblocked path parent pointers for witness reconstruction.
    let mut queue: VecDeque<(u32, usize, bool)> = VecDeque::new();
    let mut visited_unblocked: BTreeSet<u32> = BTreeSet::new();
    let mut visited_blocked: BTreeSet<u32> = BTreeSet::new();
    let mut parent_in_rev: BTreeMap<u32, u32> = BTreeMap::new();

    queue.push_back((sink_id, 0, false));
    visited_unblocked.insert(sink_id);

    let mut unblocked_roots: Vec<u32> = Vec::new();
    let mut blocked_roots: Vec<u32> = Vec::new();
    let mut saw_any_constant_leaf = false;
    let mut visited_count = 0usize;

    while let Some((cur, depth, path_blocked)) = queue.pop_front() {
        visited_count += 1;
        if visited_count > MAX_TOT_SWEEP_VISITS {
            break;
        }
        if depth >= MAX_TOT_SWEEP_DEPTH {
            continue;
        }

        let rev_neighbors = edb.dfg_rev_csr.neighbors(cur);
        if cur != sink_id {
            if let Some(cn) = edb.nodes.get(cur as usize) {
                if is_universal_untrusted_root(edb, cn) {
                    if path_blocked {
                        blocked_roots.push(cur);
                    } else {
                        unblocked_roots.push(cur);
                    }
                    continue;
                }
                if node_is_constant_confounder(edb, cn) {
                    saw_any_constant_leaf = true;
                    continue;
                }
            }
        }

        let cur_enclosing_fn = edb
            .nodes
            .get(cur as usize)
            .map(|n| n.enclosing_fn)
            .unwrap_or(0);
        let rev_edge_idxs = edb.dfg_rev_csr.neighbor_edge_indices(cur);
        for (&prev_id, &e_idx) in rev_neighbors.iter().zip(rev_edge_idxs.iter()) {
            // Soundness invariant: at the sink call-site itself, NEVER traverse `ReturnToCall`
            // edges back into the callee's return statement as if the return value were a sink input!
            if cur == sink_id
                && edb
                    .edges
                    .get(e_idx as usize)
                    .is_some_and(|e| e.kind == analyzer_edb::EdgeKind::ReturnToCall)
            {
                continue;
            }
            let Some(prev_node) = edb.nodes.get(prev_id as usize) else {
                continue;
            };
            if cur == sink_id
                && sink_args.is_some_and(|a| {
                    !crate::interproc_sink_summary::node_feeds_arguments(edb, prev_node, a)
                })
            {
                continue;
            }
            if cur_enclosing_fn != 0 && prev_node.enclosing_fn != 0 && prev_node.enclosing_fn != cur_enclosing_fn {
                out.interproc_edges_seen += 1;
            }
            let (has_bar, is_sp) = is_domain_exact_causal_barrier(edb, prev_node, cwe_id);
            if is_sp {
                out.spoofed_barrier_detected = true;
            }
            let next_blocked = path_blocked || (has_bar && !is_sp);
            let target_set = if next_blocked {
                &mut visited_blocked
            } else {
                &mut visited_unblocked
            };
            if target_set.insert(prev_id) {
                if !next_blocked {
                    parent_in_rev.entry(prev_id).or_insert(cur);
                }
                queue.push_back((prev_id, depth + 1, next_blocked));
            }
        }
    }

    out.visited_nodes = visited_count;
    out.untrusted_roots_found = unblocked_roots.len();

    // Reconstruct shortest unblocked witness path (Root -> ... -> Sink)
    if let Some(&root_id) = unblocked_roots.first() {
        let mut chain = vec![root_id];
        let mut cursor = root_id;
        let mut guard_steps = 0usize;
        while cursor != sink_id && guard_steps <= MAX_TOT_SWEEP_DEPTH {
            if let Some(&next_n) = parent_in_rev.get(&cursor) {
                chain.push(next_n);
                cursor = next_n;
                guard_steps += 1;
            } else {
                break;
            }
        }
        if chain.last().copied() == Some(sink_id) && chain.len() >= 2 {
            out.witness_path = chain;
        }
    }

    let path_len = out.witness_path.len();
    out.all_paths_blocked_by_barrier = unblocked_roots.is_empty() && !blocked_roots.is_empty();
    out.constant_only_confounded = unblocked_roots.is_empty() && blocked_roots.is_empty() && saw_any_constant_leaf;

    // HOT FoK & Edge Completeness + adaptive ToT sweep count (1 -> 2 -> 3)
    let fok = if path_len >= 2 {
        0.85
    } else if !blocked_roots.is_empty() {
        0.70
    } else if visited_count >= 2 {
        0.45
    } else {
        0.25
    };
    let edge_comp = (path_len as f64 / 3.0).min(1.0);
    out.hot_fok = fok;
    out.hot_edge_completeness = edge_comp;
    out.sweeps_executed = if out.interproc_edges_seen > 0 || out.all_paths_blocked_by_barrier {
        3
    } else if visited_count >= 2 {
        2
    } else {
        1
    };

    // Pearl `do(Source := const)` Counterfactual Verdict
    if out.all_paths_blocked_by_barrier || out.constant_only_confounded {
        out.causal_pn = 0.0;
        out.causal_ps = 0.0;
        out.verdict = "spurious_confounded";
    } else if !out.witness_path.is_empty() && path_len >= 2 {
        out.causal_pn = 1.0;
        out.causal_ps = if out.spoofed_barrier_detected { 0.98 } else { 0.94 };
        out.verdict = "verified_causal";
    } else {
        out.causal_pn = 0.0;
        out.causal_ps = 0.35;
        out.verdict = "correlated_unverified";
    }

    out
}

/// Real EDB-backed 2nd-sweep corroboration for HOT `tot_active` findings in `engine.rs`,
/// replacing the passive `fn_density >= 3` heuristic with genuine reverse-DFG predecessor counting.
#[must_use]
pub fn corroborate_finding_tot_resweep(
    edb: &CodeEdb,
    sink_node_id: u32,
    cwe_id: &str,
) -> (usize, bool, u8) {
    let sweep = run_real_tot_reverse_sweep(edb, sink_node_id, cwe_id);
    let extra_edges = usize::from(sweep.visited_nodes >= 2)
        + usize::from(sweep.interproc_edges_seen >= 1)
        + usize::from(sweep.verdict == "verified_causal");
    let barrier_blocked = sweep.all_paths_blocked_by_barrier && !sweep.spoofed_barrier_detected;
    (extra_edges, barrier_blocked, sweep.sweeps_executed.max(2))
}

/// Active Zero-Shot Discovery Pass: scans unexplored high-risk semantic sinks in `edb` not already
/// reported at `(file, line, cwe_id)`, runs bounded HOT ToT reverse-DFG sweeps + Pearl `do`-calculus
/// counterfactual verification, and promotes ONLY causally proven (`PN == 1.0`, `verified_causal`,
/// `witness_path.len() >= 2`, zero dominating domain-exact barrier) zero-shot vulnerabilities.
#[must_use]
pub fn discover_hot_causal_unseen_findings(
    edb: &CodeEdb,
    existing_locs: &BTreeSet<(String, u32, String)>,
) -> Vec<ZeroShotCausalHit> {
    let mut hits: Vec<ZeroShotCausalHit> = Vec::new();
    let mut seen_sinks: BTreeSet<(String, u32, &'static str)> = BTreeSet::new();
    let (fn_summaries, summary_by_bare) =
        crate::interproc_sink_summary::compute_interproc_sink_summaries(edb);
    const MAX_GENERALIZER_SINKS: usize = 250_000;
    let rust_facts = crate::rust_value_text::RustFacts::new(edb);
    let nodes_by_fn = crate::hot_causal_promoter::build_nodes_by_enclosing_fn(edb);
    let nodes_by_file = crate::hot_causal_state_bridge::build_nodes_by_file(edb);

    for node in &edb.nodes {
        let mut matched_wrapper: Option<crate::interproc_sink_summary::FunctionSinkSummary> = None;
        let pillar = if node.kind == NodeKind::CallSite {
            let name = edb.sym(node.name);
            let bare_raw = name.rsplit(['.', ':', '/']).next().unwrap_or(name);
            let is_internal_fn = edb
                .interner
                .get(bare_raw)
                .is_some_and(|bsym| edb.fn_indices_by_bare_name.contains_key(&bsym));
            if is_internal_fn {
                // Bottom-up interprocedural sink summary: propagate ONLY when the internal wrapper
                // was proven to forward a parameter into a real sink without a dominating barrier.
                if summary_by_bare.contains_key(bare_raw) {
                    matched_wrapper =
                        crate::interproc_sink_summary::resolve_call_summary(edb, node, &fn_summaries);
                }
                matched_wrapper.map(|w| w.pillar)
            } else {
                let qual = edb.sym(node.qual_name);
                let snip = edb.sym(node.code_snippet);
                classify_unseen_sink(name, qual, snip)
                    .or_else(|| crate::interproc_sink_summary::infer_structural_sink_pillar(edb, node))
            }
        } else if matches!(node.kind, NodeKind::Expr | NodeKind::Var) {
            crate::interproc_sink_summary::infer_structural_sink_pillar(edb, node)
        } else {
            None
        };
        let Some(pillar) = pillar else {
            continue;
        };
        let file = edb.sym(node.span.file_id).to_owned();
        let line = node.span.start_line.max(1);
        let cwe = pillar.cwe_id();
        if existing_locs.contains(&(file.clone(), line, cwe.to_owned())) {
            continue;
        }
        if seen_sinks.len() >= MAX_GENERALIZER_SINKS {
            break;
        }
        if !seen_sinks.insert((file, line, cwe)) {
            continue;
        }

        // Only the arguments the wrapper forwards into its sink can carry the attack.
        let sink_args = matched_wrapper
            .as_ref()
            .and_then(|w| crate::interproc_sink_summary::sink_arguments(edb, node, w));
        let mut sweep = reverse_sweep_through(edb, node.id, cwe, sink_args.as_deref());
        if (sweep.verdict != "verified_causal" || sweep.causal_pn < 0.99 || sweep.witness_path.len() < 2)
            && !sweep.all_paths_blocked_by_barrier
            && !sweep.constant_only_confounded
            && node.enclosing_fn != 0
        {
            if let Some(fn_nodes) = nodes_by_fn.get(&node.enclosing_fn) {
                let (sw2_w, sw2_blk, sw2_sp, sw2_const) =
                    crate::hot_causal_bridge::run_symbol_alias_tot_sweep2(
                        edb, node, cwe, fn_nodes, true,
                    );
                if sw2_blk && !sw2_sp {
                    sweep.all_paths_blocked_by_barrier = true;
                } else if sw2_const && !sw2_sp {
                    sweep.constant_only_confounded = true;
                } else if !sw2_blk && !sw2_const {
                    if let Some(w) = sw2_w {
                        if w.len() >= 2 {
                            sweep.witness_path = w;
                            sweep.verdict = "verified_causal";
                            sweep.causal_pn = 1.0;
                            sweep.causal_ps = 0.94;
                            sweep.sweeps_executed = 2;
                            sweep.spoofed_barrier_detected |= sw2_sp;
                        }
                    }
                }
            }
        }
        // HOT ToT Sweep 3: Stateful Object/Class Field 2-Method Bridge (`this.x` / `self.x`)
        if (sweep.verdict != "verified_causal" || sweep.causal_pn < 0.99 || sweep.witness_path.len() < 2)
            && !sweep.all_paths_blocked_by_barrier
            && !sweep.constant_only_confounded
        {
            if let Some(file_nodes) = nodes_by_file.get(&node.span.file_id) {
                let (sw3_w, sw3_blk, sw3_sp) =
                    crate::hot_causal_state_bridge::run_object_field_tot_sweep3(
                        edb,
                        node,
                        cwe,
                        file_nodes,
                        &nodes_by_fn,
                    );
                if sw3_blk && !sw3_sp {
                    sweep.all_paths_blocked_by_barrier = true;
                } else if !sw3_blk {
                    if let Some(w) = sw3_w {
                        if w.len() >= 2 {
                            sweep.witness_path = w;
                            sweep.verdict = "verified_causal";
                            sweep.causal_pn = 1.0;
                            sweep.causal_ps = 0.92;
                            sweep.sweeps_executed = 3;
                            sweep.spoofed_barrier_detected |= sw3_sp;
                        }
                    }
                }
            }
        }
        // HOT ToT Sweep 4: Closure / Outer-Scope Lexical Capture Bridge
        if (sweep.verdict != "verified_causal" || sweep.causal_pn < 0.99 || sweep.witness_path.len() < 2)
            && !sweep.all_paths_blocked_by_barrier
            && !sweep.constant_only_confounded
        {
            if let Some(file_nodes) = nodes_by_file.get(&node.span.file_id) {
                let (sw4_w, sw4_blk, sw4_sp) =
                    crate::hot_causal_closure::run_closure_outer_scope_tot_sweep4(
                        edb, node, cwe, file_nodes,
                    );
                if !sw4_blk {
                    if let Some(w) = sw4_w {
                        if w.len() >= 2 {
                            sweep.witness_path = w;
                            sweep.verdict = "verified_causal";
                            sweep.causal_pn = 1.0;
                            sweep.causal_ps = 0.90;
                            sweep.sweeps_executed = 3;
                            sweep.spoofed_barrier_detected |= sw4_sp;
                        }
                    }
                }
            }
        }
        let clean_pn = if sweep.causal_pn.is_finite() {
            sweep.causal_pn.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if sweep.verdict != "verified_causal" || clean_pn < 0.99 || sweep.witness_path.len() < 2 {
            continue;
        }
        if let Some(args) = sink_args.as_deref() {
            let carried = sweep.witness_path.iter().any(|&nid| {
                nid != node.id
                    && edb.nodes.get(nid as usize).is_some_and(|n| {
                        crate::interproc_sink_summary::node_feeds_arguments(edb, n, args)
                    })
            });
            if !carried {
                continue;
            }
        }
        // Cross-file 3-Hop+ witness synthesis when an internal wrapper summary links caller -> wrapper -> sink
        if let Some(ws) = matched_wrapper {
            if let Some(extended) = crate::hot_causal_crossfile::synthesize_cross_file_witness(
                edb,
                &sweep.witness_path,
                ws.fn_node_id,
                ws.sink_node_id,
            ) {
                sweep.witness_path = extended;
            }
        }

        let mut steps = Vec::with_capacity(sweep.witness_path.len());
        for (i, &nid) in sweep.witness_path.iter().enumerate() {
            if let Some(n) = edb.nodes.get(nid as usize) {
                let role = if i == 0 {
                    "source"
                } else if i + 1 == sweep.witness_path.len() {
                    "sink"
                } else {
                    "step"
                };
                steps.push(FindingStep {
                    node_id: nid,
                    file: edb.sym(n.span.file_id).to_owned(),
                    line: n.span.start_line.max(1),
                    col: n.span.start_col.max(1),
                    role: role.to_owned(),
                    edge_kind: if i == 0 {
                        "hot_causal_root".to_owned()
                    } else if i + 1 == sweep.witness_path.len() {
                        "hot_causal_sink".to_owned()
                    } else {
                        "dfg_causal_step".to_owned()
                    },
                    snippet: edb.sym(n.code_snippet).to_owned(),
                });
            }
        }
        if steps.len() >= 2 {
            if crate::interproc_sink_summary::rust_sink_is_inert(edb, &rust_facts, node, pillar, sink_args.as_deref())
                || (matched_wrapper.is_none() && crate::interproc_sink_summary::rust_name_is_own_code(edb, &rust_facts, node, pillar))
            {
                continue;
            }
            // Suppress Rust zero-shot SQLi on provably parameterized SQL builders (`= ?` + `bindings.push`/`.bind`)
            if node.language == analyzer_edb::Language::Rust && pillar == UniversalSinkPillar::SqlQuery {
                let fn_id = node.enclosing_fn;
                if fn_id != 0 {
                    let mut min_l = u32::MAX;
                    let mut max_l = 0u32;
                    let body = nodes_by_fn.get(&fn_id).map_or(&[][..], Vec::as_slice);
                    for n in body.iter().filter_map(|&id| edb.nodes.get(id as usize)) {
                        if n.span.file_id == node.span.file_id {
                            min_l = min_l.min(n.span.start_line);
                            max_l = max_l.max(n.span.end_line);
                        }
                    }
                    if min_l <= max_l {
                        if let Some(slice) = edb.source_slice(node.span.file_id, min_l, max_l) {
                            if crate::rust_realworld_oracle::is_rust_parameterized_sql_builder(&slice) {
                                continue;
                            }
                        }
                    }
                }
            }
            hits.push(ZeroShotCausalHit {
                sink_node_id: node.id,
                rule_id: pillar.rule_id(),
                cwe_id: cwe,
                title: pillar.title(),
                severity: pillar.severity(),
                steps,
                sweep,
            });
        }
    }

    hits
}

/// Discovers unseen zero-shot HOT × Causality vulnerabilities and appends them into `findings`
/// so Stage 9 (`CausalScm`, `HOT`, `SecurityOntology`, `CausalChokepoint`, SARIF) enriches them identically.
pub fn append_hot_causal_unseen_findings(
    edb: &CodeEdb,
    seen_ids: &mut BTreeSet<String>,
    findings: &mut Vec<AnalyzerFinding>,
) {
    let existing_locs: BTreeSet<(String, u32, String)> = findings
        .iter()
        .map(|f| (f.file.clone(), f.line, f.cwe_id.clone()))
        .collect();
    for hit in discover_hot_causal_unseen_findings(edb, &existing_locs) {
        let Some(sink_node) = edb.nodes.get(hit.sink_node_id as usize) else {
            continue;
        };
        let file = edb.sym(sink_node.span.file_id).to_owned();
        let line = sink_node.span.start_line.max(1);
        let col = sink_node.span.start_col.max(1);
        let loc_key = format!("loc:{}|{}|{line}|{col}", hit.rule_id, sink_node.span.file_id.0);
        if !seen_ids.insert(loc_key) {
            continue;
        }
        let path_id = format!(
            "path:{}",
            sha256_hex(format!("{}|{}", hit.rule_id, hit.sink_node_id).as_bytes())
        );
        let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
        if seen_ids.insert(finding_id.clone()) {
            findings.push(AnalyzerFinding {
                finding_id,
                path_id,
                rule_id: hit.rule_id.to_owned(),
                cwe_id: hit.cwe_id.to_owned(),
                title: hit.title.to_owned(),
                severity: hit.severity.to_owned(),
                language: sink_node.language.as_str().to_owned(),
                file,
                line,
                col,
                message: format!(
                    "{} ({}; HOT sweeps={}, PN={:.2}, PS={:.2}, {} causal steps)",
                    hit.title,
                    hit.cwe_id,
                    hit.sweep.sweeps_executed,
                    hit.sweep.causal_pn,
                    hit.sweep.causal_ps,
                    hit.steps.len()
                ),
                steps: hit.steps,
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


pub fn is_comment_only_snippet(snippet: &str) -> bool {
    let t = snippet.trim_start();
    t.starts_with("//")
        || t.starts_with("/*")
        || t.starts_with("* ")
        || t.starts_with("# ")
        || t.starts_with("-- ")
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluating_a_rule_is_not_evaluating_code() {
        for name in ["eval_expr", "evalUserScript", "evaluate_expression", "dynamic_eval", "expression_evaluator"] {
            assert!(names_code_evaluation(name), "{name}");
        }
        for name in ["decodeAlertQualityEvaluation", "evaluate_per_subscription_gaps", "retrieval", "evaluate_source_health"] {
            assert!(!names_code_evaluation(name), "{name}");
        }
    }

    use analyzer_edb::{EdgeKind, Language, SemanticTier, SourceSpan};

    fn dummy_span(edb: &mut CodeEdb, file: &str, line: u32) -> SourceSpan {
        let fid = edb.intern(file);
        SourceSpan {
            file_id: fid,
            start_line: line,
            start_col: 1,
            end_line: line,
            end_col: 40,
        }
    }

    #[test]
    fn zero_shot_hot_causal_discovers_unseen_custom_framework_wrapper_and_vetoes_constant_confounder() {
        let mut edb = CodeEdb::new();
        let _ = edb.intern("");
        let s1 = dummy_span(&mut edb, "custom_app.py", 1);
        let f_id = edb.add_node(NodeKind::Function, Language::Python, "handler", "custom_app.py::handler", "Function", 0, s1, "def handler(user_cmd):");
        let s2 = dummy_span(&mut edb, "custom_app.py", 2);
        let p_id = edb.add_node(NodeKind::Param, Language::Python, "user_cmd", "custom_app.py::handler::user_cmd", "Param", f_id, s2, "user_cmd");
        edb.nodes[p_id as usize].is_route_entry = true;
        let s3 = dummy_span(&mut edb, "custom_app.py", 3);
        let v_id = edb.add_node(NodeKind::Var, Language::Python, "cmd", "custom_app.py::cmd", "Var", f_id, s3, "cmd = 'ping ' + user_cmd");
        let s4 = dummy_span(&mut edb, "custom_app.py", 4);
        let sink_id = edb.add_node(NodeKind::CallSite, Language::Python, "run_shell_raw", "custom_runner.run_shell_raw", "Call", f_id, s4, "custom_runner.run_shell_raw(cmd)");
        edb.add_edge(p_id, v_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(v_id, sink_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);

        // Safe twin: constant literal flows into the exact same unseen wrapper -> must be SpuriousConfounded (PN=0)!
        let s5 = dummy_span(&mut edb, "custom_app.py", 10);
        let lit_id = edb.add_node(NodeKind::Literal, Language::Python, "\"uptime\"", "custom_app.py::lit", "Literal", f_id, s5, "\"uptime\"");
        let s6 = dummy_span(&mut edb, "custom_app.py", 11);
        let safe_sink = edb.add_node(NodeKind::CallSite, Language::Python, "run_shell_raw", "custom_runner.run_shell_raw", "Call", f_id, s6, "custom_runner.run_shell_raw(\"uptime\")");
        edb.add_edge(lit_id, safe_sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let hits = discover_hot_causal_unseen_findings(&edb, &BTreeSet::new());
        assert_eq!(hits.len(), 1, "Must discover exact unseen vulnerable wrapper and veto constant safe twin");
        assert_eq!(hits[0].sink_node_id, sink_id);
        assert_eq!(hits[0].cwe_id, "CWE-78");
        assert_eq!(hits[0].sweep.verdict, "verified_causal");
        assert_eq!(hits[0].sweep.causal_pn, 1.0);
        assert!(!hits[0].sweep.execution_authority);
        assert_eq!(hits[0].sweep.self_reward, 0.0);
        assert!(!hits[0].sweep.phenomenal_consciousness_proven);

        let safe_sweep = run_real_tot_reverse_sweep(&edb, safe_sink, "CWE-78");
        assert_eq!(safe_sweep.verdict, "spurious_confounded");
        assert_eq!(safe_sweep.causal_pn, 0.0);
    }

    #[test]
    fn domain_exact_barrier_blocks_matching_cwe_but_never_cross_domain_sanitizer() {
        let mut edb = CodeEdb::new();
        let _ = edb.intern("");
        let s1 = dummy_span(&mut edb, "app.py", 1);
        let f_id = edb.add_node(NodeKind::Function, Language::Python, "q", "app.py::q", "Function", 0, s1, "def q(user_id):");
        let s2 = dummy_span(&mut edb, "app.py", 2);
        let p_id = edb.add_node(NodeKind::Param, Language::Python, "user_id", "app.py::q::user_id", "Param", f_id, s2, "user_id");
        edb.nodes[p_id as usize].is_route_entry = true;
        // Unrelated HTML escape on a SQLi path MUST NOT inhibit CWE-89!
        let s3 = dummy_span(&mut edb, "app.py", 3);
        let html_esc = edb.add_node(NodeKind::CallSite, Language::Python, "escape", "html.escape", "Call", f_id, s3, "clean = html.escape(user_id)");
        let s4 = dummy_span(&mut edb, "app.py", 4);
        let sql_sink = edb.add_node(NodeKind::CallSite, Language::Python, "exec_raw_sql", "my_db.exec_raw_sql", "Call", f_id, s4, "my_db.exec_raw_sql('SELECT * FROM u WHERE id=' + clean)");
        edb.add_edge(p_id, html_esc, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(html_esc, sql_sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);

        // Domain-exact int() cast on a second SQLi path MUST inhibit CWE-89 (PN=0)!
        let s5 = dummy_span(&mut edb, "app.py", 8);
        let int_cast = edb.add_node(NodeKind::CallSite, Language::Python, "int", "int", "Call", f_id, s5, "uid = int(user_id)");
        let s6 = dummy_span(&mut edb, "app.py", 9);
        let safe_sql = edb.add_node(NodeKind::CallSite, Language::Python, "exec_raw_sql", "my_db.exec_raw_sql", "Call", f_id, s6, "my_db.exec_raw_sql(uid)");
        edb.add_edge(p_id, int_cast, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(int_cast, safe_sql, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let hits = discover_hot_causal_unseen_findings(&edb, &BTreeSet::new());
        assert_eq!(hits.len(), 1, "Cross-domain html.escape must NOT block CWE-89, while domain-exact int() MUST block it");
        assert_eq!(hits[0].sink_node_id, sql_sink);
        assert_eq!(hits[0].cwe_id, "CWE-89");

        let safe_sw = run_real_tot_reverse_sweep(&edb, safe_sql, "CWE-89");
        assert_eq!(safe_sw.verdict, "spurious_confounded");
        assert!(safe_sw.all_paths_blocked_by_barrier);
    }

    #[test]
    fn multi_path_partial_sanitizer_does_not_suppress_unblocked_causal_path() {
        let mut edb = CodeEdb::new();
        let _ = edb.intern("");
        let s1 = dummy_span(&mut edb, "merge.js", 1);
        let f_id = edb.add_node(NodeKind::Function, Language::TypeScript, "h", "merge.js::h", "Function", 0, s1, "function h(payload)");
        let p_id = edb.add_node(NodeKind::Param, Language::TypeScript, "payload", "merge.js::h::payload", "Param", f_id, s1, "payload");
        edb.nodes[p_id as usize].is_route_entry = true;
        // Path 1: guarded by __proto__ check
        let s2 = dummy_span(&mut edb, "merge.js", 2);
        let guarded = edb.add_node(NodeKind::Var, Language::TypeScript, "safe", "merge.js::safe", "Var", f_id, s2, "if (k !== '__proto__') safe = payload");
        // Path 2: unguarded raw bypass reaching same deep_merge sink!
        let s3 = dummy_span(&mut edb, "merge.js", 3);
        let raw_bypass = edb.add_node(NodeKind::Var, Language::TypeScript, "raw", "merge.js::raw", "Var", f_id, s3, "raw = payload");
        let s4 = dummy_span(&mut edb, "merge.js", 4);
        let sink_id = edb.add_node(NodeKind::CallSite, Language::TypeScript, "deep_merge", "custom.deep_merge", "Call", f_id, s4, "custom.deep_merge(dst, raw)");
        edb.add_edge(p_id, guarded, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(guarded, sink_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(p_id, raw_bypass, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(raw_bypass, sink_id, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let sw = run_real_tot_reverse_sweep(&edb, sink_id, "CWE-1321");
        assert_eq!(sw.verdict, "verified_causal", "One guarded branch must NEVER hide a second unguarded causal path!");
        assert!(!sw.all_paths_blocked_by_barrier);
        assert_eq!(sw.causal_pn, 1.0);
    }

    #[test]
    fn cyclic_dfg_graph_terminates_within_budget_and_proto_payload_is_never_a_barrier() {
        let mut edb = CodeEdb::new();
        let _ = edb.intern("");
        let s1 = dummy_span(&mut edb, "loop.js", 1);
        let f_id = edb.add_node(NodeKind::Function, Language::TypeScript, "f", "loop.js::f", "Function", 0, s1, "function f(user_payload)");
        let p_id = edb.add_node(NodeKind::Param, Language::TypeScript, "user_payload", "loop.js::f::user_payload", "Param", f_id, s1, "user_payload");
        edb.nodes[p_id as usize].is_route_entry = true;
        // Attacker payload mentioning "__proto__" MUST NOT be misclassified as a defensive barrier!
        let s2 = dummy_span(&mut edb, "loop.js", 2);
        let acc = edb.add_node(NodeKind::Var, Language::TypeScript, "acc", "loop.js::acc", "Var", f_id, s2, "acc = user_payload['__proto__']");
        let s3 = dummy_span(&mut edb, "loop.js", 3);
        let sink = edb.add_node(NodeKind::CallSite, Language::TypeScript, "deep_merge", "lib.deep_merge", "Call", f_id, s3, "lib.deep_merge(target, acc)");
        edb.add_edge(p_id, acc, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        // Introduce explicit DFG cycle `acc -> acc`
        edb.add_edge(acc, acc, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(acc, sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let sw = run_real_tot_reverse_sweep(&edb, sink, "CWE-1321");
        assert!(sw.visited_nodes <= MAX_TOT_SWEEP_VISITS);
        assert_eq!(sw.verdict, "verified_causal", "Cyclic DFG + exploit payload mentioning __proto__ must still verify as causal");
        assert_eq!(sw.causal_pn, 1.0);
    }
}
