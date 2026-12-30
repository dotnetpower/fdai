// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified 8-language Relational Code EDB Schema (`CodeEdb`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::budget::CoverageLimit;
use crate::csr::{ColumnarRelation, CsrGraph};
use crate::interner::{fnv1a64, sha256_hex, StringInterner, SymId};

/// Supported ecosystems (12 languages + IaC/CI workflows).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    Java,
    CSharp,
    Go,
    CCpp,
    Kotlin,
    Php,
    Ruby,
    Swift,
    IaCWorkflow,
}

impl Language {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::Java => "java",
            Self::CSharp => "csharp",
            Self::Go => "go",
            Self::CCpp => "cpp",
            Self::Kotlin => "kotlin",
            Self::Php => "php",
            Self::Ruby => "ruby",
            Self::Swift => "swift",
            Self::IaCWorkflow => "iac_workflow",
        }
    }

    #[must_use]
    pub fn from_path(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".rs") {
            Some(Self::Rust)
        } else if lower.ends_with(".py") {
            Some(Self::Python)
        } else if lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".js")
            || lower.ends_with(".jsx")
            || lower.ends_with(".mjs")
            || lower.ends_with(".cjs")
        {
            Some(Self::TypeScript)
        } else if lower.ends_with(".java") {
            Some(Self::Java)
        } else if lower.ends_with(".kt") || lower.ends_with(".kts") {
            Some(Self::Kotlin)
        } else if lower.ends_with(".php") {
            Some(Self::Php)
        } else if lower.ends_with(".rb") {
            Some(Self::Ruby)
        } else if lower.ends_with(".swift") {
            Some(Self::Swift)
        } else if lower.ends_with(".cs") || lower.ends_with(".cshtml") {
            Some(Self::CSharp)
        } else if lower.ends_with(".go") {
            Some(Self::Go)
        } else if lower.ends_with(".c")
            || lower.ends_with(".cc")
            || lower.ends_with(".cpp")
            || lower.ends_with(".cxx")
            || lower.ends_with(".h")
            || lower.ends_with(".hpp")
        {
            Some(Self::CCpp)
        } else if lower.ends_with(".yml")
            || lower.ends_with(".yaml")
            || lower.ends_with(".tf")
            || lower.ends_with(".hcl")
            || lower.ends_with(".sql")
            || lower.ends_with(".sh")
            || lower.ends_with(".bash")
            || lower.ends_with("dockerfile")
            || lower.contains("dockerfile.")
        {
            Some(Self::IaCWorkflow)
        } else {
            None
        }
    }
}

/// Source location span with interned `file_id`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceSpan {
    pub file_id: SymId,
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u16)]
pub enum NodeKind {
    File = 0,
    Function = 1,
    Param = 2,
    Var = 3,
    CallSite = 4,
    Expr = 5,
    Literal = 6,
    FieldAccess = 7,
    Return = 8,
    BranchGuard = 9,
    WorkflowStep = 10,
    IacResource = 11,
    AllocSite = 12,
}

impl NodeKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Function => "function",
            Self::Param => "param",
            Self::Var => "var",
            Self::CallSite => "call_site",
            Self::Expr => "expr",
            Self::Literal => "literal",
            Self::FieldAccess => "field_access",
            Self::Return => "return",
            Self::BranchGuard => "branch_guard",
            Self::WorkflowStep => "workflow_step",
            Self::IacResource => "iac_resource",
            Self::AllocSite => "alloc_site",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u16)]
pub enum EdgeKind {
    DefUse = 1,
    Call = 2,
    ArgToParam = 3,
    ReturnToCall = 4,
    FieldStore = 5,
    FieldLoad = 6,
    ContainerPut = 7,
    ContainerGet = 8,
    ClosureCapture = 9,
    CfgNext = 10,
    CfgTrue = 11,
    CfgFalse = 12,
    Sanitizes = 13,
    FrameworkDi = 14,
    CrossBoundaryFlow = 15,
    Alloc = 16,
    Free = 17,
    UseAfter = 18,
}

impl EdgeKind {
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        self as u16
    }

    #[must_use]
    pub const fn from_u16(v: u16) -> Option<Self> {
        match v {
            1 => Some(Self::DefUse),
            2 => Some(Self::Call),
            3 => Some(Self::ArgToParam),
            4 => Some(Self::ReturnToCall),
            5 => Some(Self::FieldStore),
            6 => Some(Self::FieldLoad),
            7 => Some(Self::ContainerPut),
            8 => Some(Self::ContainerGet),
            9 => Some(Self::ClosureCapture),
            10 => Some(Self::CfgNext),
            11 => Some(Self::CfgTrue),
            12 => Some(Self::CfgFalse),
            13 => Some(Self::Sanitizes),
            14 => Some(Self::FrameworkDi),
            15 => Some(Self::CrossBoundaryFlow),
            16 => Some(Self::Alloc),
            17 => Some(Self::Free),
            18 => Some(Self::UseAfter),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_dataflow(self) -> bool {
        matches!(
            self,
            Self::DefUse
                | Self::ArgToParam
                | Self::ReturnToCall
                | Self::FieldStore
                | Self::FieldLoad
                | Self::ContainerPut
                | Self::ContainerGet
                | Self::ClosureCapture
                | Self::FrameworkDi
                | Self::CrossBoundaryFlow
        )
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DefUse => "def_use",
            Self::Call => "call",
            Self::ArgToParam => "arg_to_param",
            Self::ReturnToCall => "return_to_call",
            Self::FieldStore => "field_store",
            Self::FieldLoad => "field_load",
            Self::ContainerPut => "container_put",
            Self::ContainerGet => "container_get",
            Self::ClosureCapture => "closure_capture",
            Self::CfgNext => "cfg_next",
            Self::CfgTrue => "cfg_true",
            Self::CfgFalse => "cfg_false",
            Self::Sanitizes => "sanitizes",
            Self::FrameworkDi => "framework_di",
            Self::CrossBoundaryFlow => "cross_boundary_flow",
            Self::Alloc => "alloc",
            Self::Free => "free",
            Self::UseAfter => "use_after",
        }
    }
}

/// Resolution tier provenance for EDB facts (Tier A Pure-Rust vs Tier B Compiler/Bytecode/IL/IR/SCIP).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SemanticTier {
    TierAPureRust,
    TierBScip,
    TierBJvmBytecode,
    TierBDotNetIl,
    TierBLlvmIr,
    TierBCompilerApi,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdbNode {
    pub id: u32,
    pub kind: NodeKind,
    pub language: Language,
    pub name: SymId,
    pub qual_name: SymId,
    pub type_name: SymId,
    pub enclosing_fn: u32,
    pub span: SourceSpan,
    pub code_snippet: SymId,
    pub active_guards: Vec<SymId>,
    pub sanitizer_domains: Vec<SymId>,
    pub field_key: SymId,
    pub is_route_entry: bool,
    pub is_constant_literal: bool,
    pub int_range: Option<(i64, i64)>,
    pub const_str: Option<SymId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdbEdge {
    pub src: u32,
    pub dst: u32,
    pub kind: EdgeKind,
    /// Optional access-path field key (`FieldStore`/`FieldLoad`/`ContainerPut`/`ContainerGet`).
    pub field_key: SymId,
    /// Optional call-site ID binding `ArgToParam` and `ReturnToCall` for IFDS matching.
    pub call_site_id: u32,
    /// Optional sanitizer context domain.
    pub sanitizer_domain: SymId,
    pub tier: SemanticTier,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FunctionMeta {
    pub fn_node_id: u32,
    pub language: Language,
    pub qual_name: SymId,
    pub bare_name: SymId,
    pub file_id: SymId,
    pub body_digest: String,
    pub param_node_ids: Vec<u32>,
    pub return_node_ids: Vec<u32>,
    pub is_route_entry: bool,
    pub has_auth_guard: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeFact {
    pub node_id: u32,
    pub type_name: SymId,
    pub super_types: Vec<SymId>,
    pub tier: SemanticTier,
}

/// High-signal raw-source adversarial, Trojan Source, AI prompt injection, or supply-chain finding.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdversarialSignal {
    pub node_id: u32,
    pub rule_id: String,
    pub cwe_id: String,
    pub message: String,
    pub severity: String,
}

/// Complete unified multi-language EDB backing all IFDS, Datalog, SMT, and Typestate analyses.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CodeEdb {
    pub interner: StringInterner,
    pub nodes: Vec<EdbNode>,
    pub edges: Vec<EdbEdge>,
    pub functions: Vec<FunctionMeta>,
    pub type_facts: Vec<TypeFact>,
    pub coverage_limits: Vec<CoverageLimit>,
    pub active_tiers: Vec<SemanticTier>,
    pub fwd_csr: CsrGraph,
    pub rev_csr: CsrGraph,
    pub dfg_fwd_csr: CsrGraph,
    pub dfg_rev_csr: CsrGraph,
    pub relations: BTreeMap<String, ColumnarRelation>,
    /// O(1) function lookup by bare name symbol (`SymId -> indices into self.functions`), built in `finalize()`.
    #[serde(default)]
    pub fn_indices_by_bare_name: BTreeMap<SymId, Vec<usize>>,
    /// Module-top-level function-alias rebinding identifiers (`sql_escape = noop`), built in `finalize()`.
    #[serde(default)]
    pub top_level_rebound_aliases: std::collections::BTreeSet<String>,
    /// Raw-source adversarial, Trojan Source, AI prompt injection, and slopsquatting signals.
    #[serde(default)]
    pub adversarial_signals: Vec<AdversarialSignal>,
    /// Multi-module application `(file_id, cwe_id)` pairs mitigated by a verified sibling helper/middleware.
    #[serde(default)]
    pub chain_mitigated_cwes: std::collections::BTreeSet<(SymId, String)>,
    /// In-memory original source text per interned `file_id` (populated by frontends, zero disk re-reads).
    #[serde(skip)]
    pub file_sources: BTreeMap<SymId, String>,
    /// Path and text of files outside the scanned folder. They only tell what the scanned code uses.
    #[serde(skip)]
    pub context_sources: Vec<(String, String)>,
    pub edb_digest: String,
}

impl CodeEdb {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns an owned 1-based inclusive line slice `[start_line..=end_line]` from in-memory `file_sources`.
    #[must_use]
    pub fn source_slice(&self, file_id: SymId, start_line: u32, end_line: u32) -> Option<String> {
        let src = self.file_sources.get(&file_id)?;
        if start_line == 0 || end_line < start_line {
            return None;
        }
        let skip = start_line.saturating_sub(1) as usize;
        let take = (end_line.saturating_sub(start_line) + 1) as usize;
        Some(src.lines().skip(skip).take(take).collect::<Vec<_>>().join("\n"))
    }

    pub fn intern(&mut self, s: &str) -> SymId {
        self.interner.intern(s)
    }

    #[must_use]
    pub fn sym(&self, id: SymId) -> &str {
        self.interner.resolve(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_node(
        &mut self,
        kind: NodeKind,
        language: Language,
        name: &str,
        qual_name: &str,
        type_name: &str,
        enclosing_fn: u32,
        span: SourceSpan,
        snippet: &str,
    ) -> u32 {
        let id = u32::try_from(self.nodes.len()).unwrap_or(u32::MAX);
        let name_id = self.interner.intern(name);
        let qual_id = self.interner.intern(qual_name);
        let type_id = self.interner.intern(type_name);
        let snip_id = self.interner.intern(snippet);
        let empty = self.interner.intern("");
        self.nodes.push(EdbNode {
            id,
            kind,
            language,
            name: name_id,
            qual_name: qual_id,
            type_name: type_id,
            enclosing_fn,
            span,
            code_snippet: snip_id,
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: empty,
            is_route_entry: false,
            is_constant_literal: kind == NodeKind::Literal,
            int_range: None,
            const_str: None,
        });
        id
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_edge(
        &mut self,
        src: u32,
        dst: u32,
        kind: EdgeKind,
        field_key: &str,
        call_site_id: u32,
        sanitizer_domain: &str,
        tier: SemanticTier,
    ) -> u32 {
        let idx = u32::try_from(self.edges.len()).unwrap_or(u32::MAX);
        let fk = self.interner.intern(field_key);
        let sd = self.interner.intern(sanitizer_domain);
        self.edges.push(EdbEdge {
            src,
            dst,
            kind,
            field_key: fk,
            call_site_id,
            sanitizer_domain: sd,
            tier,
        });
        if !self.active_tiers.contains(&tier) {
            self.active_tiers.push(tier);
        }
        idx
    }

    pub fn add_coverage_limit(&mut self, code: impl Into<String>, detail: impl Into<String>) {
        let limit = CoverageLimit::new(code, detail);
        if !self.coverage_limits.contains(&limit) {
            self.coverage_limits.push(limit);
        }
    }

    /// Materializes CSR indices, columnar EDB relations, and the canonical SHA-256 EDB digest.
    pub fn finalize(&mut self) {
        let n = self.nodes.len();
        let mut all_fwd = Vec::with_capacity(self.edges.len());
        let mut all_rev = Vec::with_capacity(self.edges.len());
        let mut dfg_fwd = Vec::with_capacity(self.edges.len());
        let mut dfg_rev = Vec::with_capacity(self.edges.len());

        let mut rel_edge = ColumnarRelation::new("edge", 3);
        let mut rel_call = ColumnarRelation::new("call", 3);
        let mut rel_field_store = ColumnarRelation::new("field_store", 3);
        let mut rel_field_load = ColumnarRelation::new("field_load", 3);
        let mut rel_cfg = ColumnarRelation::new("cfg", 3);
        let mut rel_node_kind = ColumnarRelation::new("node_kind", 2);
        let mut rel_node_type = ColumnarRelation::new("node_type", 2);
        let mut rel_alloc = ColumnarRelation::new("alloc", 2);
        let mut rel_free = ColumnarRelation::new("free", 2);

        for node in &self.nodes {
            rel_node_kind.push_unchecked(vec![node.id, node.kind as u32]);
            if !self.interner.resolve(node.type_name).is_empty() {
                rel_node_type.push_unchecked(vec![node.id, node.type_name.as_u32()]);
            }
        }
        for tf in &self.type_facts {
            rel_node_type.push_unchecked(vec![tf.node_id, tf.type_name.as_u32()]);
            for &sup in &tf.super_types {
                rel_node_type.push_unchecked(vec![tf.node_id, sup.as_u32()]);
            }
        }

        for (i, e) in self.edges.iter().enumerate() {
            let idx = u32::try_from(i).unwrap_or(u32::MAX);
            let k = e.kind.as_u16();
            all_fwd.push((e.src, e.dst, k, idx));
            all_rev.push((e.dst, e.src, k, idx));
            rel_edge.push_unchecked(vec![e.src, e.dst, u32::from(k)]);

            if e.kind.is_dataflow() {
                dfg_fwd.push((e.src, e.dst, k, idx));
                dfg_rev.push((e.dst, e.src, k, idx));
            }
            match e.kind {
                EdgeKind::Call => {
                    rel_call.push_unchecked(vec![e.src, e.dst, e.call_site_id]);
                }
                EdgeKind::FieldStore | EdgeKind::ContainerPut => {
                    rel_field_store.push_unchecked(vec![e.src, e.dst, e.field_key.as_u32()]);
                }
                EdgeKind::FieldLoad | EdgeKind::ContainerGet => {
                    rel_field_load.push_unchecked(vec![e.src, e.dst, e.field_key.as_u32()]);
                }
                EdgeKind::CfgNext | EdgeKind::CfgTrue | EdgeKind::CfgFalse => {
                    rel_cfg.push_unchecked(vec![e.src, e.dst, u32::from(k)]);
                }
                EdgeKind::Alloc => {
                    rel_alloc.push_unchecked(vec![e.src, e.dst]);
                }
                EdgeKind::Free => {
                    rel_free.push_unchecked(vec![e.src, e.dst]);
                }
                _ => {}
            }
        }

        self.fn_indices_by_bare_name.clear();
        for (idx, fm) in self.functions.iter().enumerate() {
            self.fn_indices_by_bare_name
                .entry(fm.bare_name)
                .or_default()
                .push(idx);
        }
        self.top_level_rebound_aliases.clear();
        for node in &self.nodes {
            let is_top = self
                .nodes
                .get(node.enclosing_fn as usize)
                .is_some_and(|en| en.kind == NodeKind::File);
            if !is_top {
                continue;
            }
            let sn = self.interner.resolve(node.code_snippet);
            if !sn.contains('=') {
                continue;
            }
            let compact: String = sn.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            if let Some((lhs_raw, rhs_raw)) = compact.split_once('=') {
                if !rhs_raw.starts_with('=') && !lhs_raw.ends_with(['!', '<', '>', '+', '-', '*', '/']) {
                    let rhs_is_fn_alias = rhs_raw.starts_with("lambda")
                        || rhs_raw.contains("=>")
                        || rhs_raw.starts_with("function(")
                        || (!rhs_raw.is_empty()
                            && !rhs_raw.contains('(')
                            && !rhs_raw.starts_with('"')
                            && !rhs_raw.starts_with('\'')
                            && rhs_raw
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.'));
                    if rhs_is_fn_alias {
                        let lhs_clean = lhs_raw
                            .strip_prefix("const")
                            .or_else(|| lhs_raw.strip_prefix("let"))
                            .or_else(|| lhs_raw.strip_prefix("var"))
                            .unwrap_or(lhs_raw);
                        if lhs_clean.len() >= 4
                            && lhs_clean
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                        {
                            self.top_level_rebound_aliases.insert(lhs_clean.to_owned());
                        }
                    }
                }
            }
        }

        self.fwd_csr = CsrGraph::from_edges(n, &all_fwd);
        self.rev_csr = CsrGraph::from_edges(n, &all_rev);
        self.dfg_fwd_csr = CsrGraph::from_edges(n, &dfg_fwd);
        self.dfg_rev_csr = CsrGraph::from_edges(n, &dfg_rev);

        for mut rel in [
            rel_edge,
            rel_call,
            rel_field_store,
            rel_field_load,
            rel_cfg,
            rel_node_kind,
            rel_node_type,
            rel_alloc,
            rel_free,
        ] {
            rel.canonicalize();
            self.relations.insert(rel.name.clone(), rel);
        }

        let mut content_acc = 0xcbf2_9ce4_8422_2325_u64;
        for f in &self.functions {
            content_acc ^= fnv1a64(f.body_digest.as_bytes());
            content_acc = content_acc.wrapping_mul(0x0100_0000_01b3);
        }
        for n in &self.nodes {
            let mut buf = [0_u8; 16];
            buf[0..4].copy_from_slice(&n.id.to_le_bytes());
            buf[4..8].copy_from_slice(&n.name.as_u32().to_le_bytes());
            buf[8..12].copy_from_slice(&n.span.file_id.as_u32().to_le_bytes());
            buf[12..16].copy_from_slice(&n.span.start_line.to_le_bytes());
            content_acc ^= fnv1a64(&buf);
            content_acc = content_acc.wrapping_mul(0x0100_0000_01b3);
        }
        for e in &self.edges {
            let mut buf = [0_u8; 10];
            buf[0..4].copy_from_slice(&e.src.to_le_bytes());
            buf[4..8].copy_from_slice(&e.dst.to_le_bytes());
            buf[8..10].copy_from_slice(&e.kind.as_u16().to_le_bytes());
            content_acc ^= fnv1a64(&buf);
            content_acc = content_acc.wrapping_mul(0x0100_0000_01b3);
        }
        let summary = format!(
            "nodes={}|edges={}|fns={}|types={}|limits={}|content={content_acc:016x}",
            self.nodes.len(),
            self.edges.len(),
            self.functions.len(),
            self.type_facts.len(),
            self.coverage_limits.len()
        );
        self.edb_digest = format!("sha256:{}", sha256_hex(summary.as_bytes()));
    }

    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        let rel_bytes: usize = self.relations.values().map(ColumnarRelation::estimated_bytes).sum();
        self.interner.estimated_bytes()
            + self.fwd_csr.estimated_bytes()
            + self.rev_csr.estimated_bytes()
            + self.dfg_fwd_csr.estimated_bytes()
            + self.dfg_rev_csr.estimated_bytes()
            + rel_bytes
            + self.nodes.len() * 128
            + self.edges.len() * 32
    }
}
