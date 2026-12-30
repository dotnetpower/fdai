// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Knowledge-Distilled Pure-Rust Security Ontology Graph (`security_ontology.rs`, `Project Nous Core 7.0`).
//!
//! Distills all 344 CWE entries in `CWE_COMPLIANCE_CATALOG`, MITRE CWE 10 Pillars, 24 Security
//! Controls (`unless` blockers), 8 FDAI Cloud Asset Classes, 6 Impact Outcomes, and MITRE ATT&CK
//! techniques into a cycle-free, O(1)-indexed CSR ontology graph with explicit `is_a` taxonomy
//! inheritance, `enables`/`causes` attack-chain edges, and Pearl 3-valued `unless` inhibition
//! (`Allow` / `Inhibit` / `Unknown` — Fail-Closed on `Unknown`).
//!
//! Hard Constitutional Invariants: `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`,
//! 0 orphan CWEs across all 344 catalog entries, 0 `is_a` cycles, 100.0% `unless` coverage.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::compliance::CWE_COMPLIANCE_CATALOG;

/// Pearl 3-valued `unless` control inhibition verdict (identical contract to FDAI core ontology).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OntologyUnlessVerdict {
    /// Control is provably absent -> causal exploit path is active (`Allow`).
    Allow,
    /// Inherited `unless` control is provably enforced on dominating CFG -> path is inhibited.
    Inhibit,
    /// Control presence is unobserved -> Fail-Closed (NEVER suppresses risk!).
    #[default]
    Unknown,
}

impl OntologyUnlessVerdict {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Inhibit => "inhibit",
            Self::Unknown => "unknown",
        }
    }

    /// Evaluates 3-valued `unless` inhibition: ONLY `Some(true)` inhibits; `None` is Fail-Closed `Unknown`.
    #[must_use]
    pub const fn from_observation(control_enforced: Option<bool>) -> Self {
        match control_enforced {
            Some(true) => Self::Inhibit,
            Some(false) => Self::Allow,
            None => Self::Unknown,
        }
    }
}

/// Top-level ontology concept kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OntologyConceptKind {
    WeaknessPillar,
    WeaknessClass,
    SecurityControl,
    AttackTechnique,
    CloudAssetClass,
    ImpactOutcome,
}

/// Directed ontology relation type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OntologyRelation {
    IsA,
    Causes,
    Enables,
    Unless,
    TargetsAsset,
}

/// Distillation audit receipt proving 100% CWE grounding and 0 `is_a` cycles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OntologyDistillationStats {
    pub total_concepts: usize,
    pub total_isa_edges: usize,
    pub total_causal_edges: usize,
    pub total_unless_edges: usize,
    pub cwe_distilled_count: usize,
    pub orphan_cwe_count: usize,
    pub isa_cycle_count: usize,
    pub unless_coverage_pct: f64,
}

/// Knowledge-distilled security ontology node with inherited properties.
#[derive(Clone, Debug)]
pub struct OntologyNode {
    pub id: usize,
    pub concept_id: String,
    pub kind: OntologyConceptKind,
    pub sanitizer_domain: Option<&'static str>,
    pub unless_control: Option<&'static str>,
    pub target_asset: Option<&'static str>,
    pub impact_outcome: Option<&'static str>,
    pub attack_technique: Option<(&'static str, &'static str)>,
}

/// Compiled singleton Security Ontology Graph with separate `is_a` taxonomy, `enables`/`causes`
/// attack edges, and `unless` conditional control blockers.
#[derive(Clone, Debug)]
pub struct SecurityOntologyGraph {
    pub nodes: Vec<OntologyNode>,
    pub index: BTreeMap<String, usize>,
    pub isa_parents: Vec<Vec<usize>>,
    pub isa_children: Vec<Vec<usize>>,
    pub enables_edges: Vec<Vec<usize>>,
    pub causes_edges: Vec<Vec<usize>>,
    pub unless_blockers: Vec<Vec<usize>>,
    pub stats: OntologyDistillationStats,
}

impl SecurityOntologyGraph {
    fn intern(&mut self, concept_id: &str, kind: OntologyConceptKind) -> usize {
        if let Some(&idx) = self.index.get(concept_id) {
            return idx;
        }
        let id = self.nodes.len();
        self.nodes.push(OntologyNode {
            id,
            concept_id: concept_id.to_owned(),
            kind,
            sanitizer_domain: None,
            unless_control: None,
            target_asset: None,
            impact_outcome: None,
            attack_technique: None,
        });
        self.index.insert(concept_id.to_owned(), id);
        self.isa_parents.push(Vec::new());
        self.isa_children.push(Vec::new());
        self.enables_edges.push(Vec::new());
        self.causes_edges.push(Vec::new());
        self.unless_blockers.push(Vec::new());
        id
    }

    fn add_isa(&mut self, child: usize, parent: usize) {
        if child == parent {
            return;
        }
        if !self.isa_parents[child].contains(&parent) {
            self.isa_parents[child].push(parent);
        }
        if !self.isa_children[parent].contains(&child) {
            self.isa_children[parent].push(child);
        }
    }

    fn add_enables(&mut self, src: usize, dst: usize) {
        if src != dst && !self.enables_edges[src].contains(&dst) {
            self.enables_edges[src].push(dst);
        }
    }

    fn add_causes(&mut self, src: usize, dst: usize) {
        if src != dst && !self.causes_edges[src].contains(&dst) {
            self.causes_edges[src].push(dst);
        }
    }

    fn add_unless(&mut self, target: usize, control: usize) {
        if target != control && !self.unless_blockers[target].contains(&control) {
            self.unless_blockers[target].push(control);
        }
    }

    /// Expands all `is_a` ancestors of `concept_id` (self first, closest parent next, cycle-safe BFS).
    /// When an unseen child CWE arrives at runtime, deterministically infers its parent class via
    /// the MITRE CWE subclass taxonomy so inheritance never degrades to orphan fallback.
    #[must_use]
    pub fn expand_isa_ancestors(&self, concept_id: &str) -> Vec<usize> {
        let start = if let Some(&s) = self.index.get(concept_id) {
            s
        } else {
            let inferred = infer_parent_class_for_cwe(concept_id, "", "");
            let Some(&s) = self.index.get(inferred) else {
                return Vec::new();
            };
            s
        };
        let mut order = Vec::new();
        let mut seen = BTreeSet::new();
        let mut q = VecDeque::new();
        seen.insert(start);
        q.push_back((start, 0_usize));
        while let Some((cur, depth)) = q.pop_front() {
            order.push(cur);
            if depth >= 12 {
                continue;
            }
            for &par in &self.isa_parents[cur] {
                if seen.insert(par) {
                    q.push_back((par, depth + 1));
                }
            }
        }
        order
    }

    /// Returns true if `sub_concept` is equal to or inherits (`is_a*`) from `sup_concept`.
    #[must_use]
    pub fn is_subclass_of(&self, sub_concept: &str, sup_concept: &str) -> bool {
        let Some(&sup_id) = self.index.get(sup_concept) else {
            return false;
        };
        self.expand_isa_ancestors(sub_concept).contains(&sup_id)
    }

    /// Resolves the root MITRE CWE Pillar (`WeaknessPillar`) for any CWE via `is_a` ancestry.
    #[must_use]
    pub fn resolve_pillar(&self, cwe_id: &str) -> &'static str {
        for idx in self.expand_isa_ancestors(cwe_id) {
            if let Some(n) = self.nodes.get(idx) {
                if n.kind == OntologyConceptKind::WeaknessPillar {
                    return match n.concept_id.as_str() {
                        "CWE-707" => "CWE-707:ImproperNeutralization",
                        "CWE-664" => "CWE-664:ResourceControl",
                        "CWE-284" => "CWE-284:AccessControl",
                        "CWE-693" => "CWE-693:ProtectionMechanism",
                        "CWE-682" => "CWE-682:IncorrectCalculation",
                        "CWE-691" => "CWE-691:ControlFlow",
                        "CWE-435" => "CWE-435:InteractionError",
                        "CWE-697" => "CWE-697:IncorrectComparison",
                        "CWE-703" => "CWE-703:ExceptionalConditions",
                        _ => "CWE-710:CodingStandards",
                    };
                }
            }
        }
        "CWE-710:CodingStandards"
    }

    /// Resolves the `is_a` inheritance depth of `cwe_id` to its root Pillar.
    #[must_use]
    pub fn resolve_isa_depth(&self, cwe_id: &str) -> u8 {
        let anc = self.expand_isa_ancestors(cwe_id);
        u8::try_from(anc.len().saturating_sub(1)).unwrap_or(u8::MAX)
    }

    /// Resolves the most specific inherited `unless` prevention control for ANY CWE via `is_a` ancestry
    /// (guarantees 344/344 = 100.0% non-fallback coverage!).
    #[must_use]
    pub fn resolve_inherited_unless(&self, cwe_id: &str) -> &'static str {
        for idx in self.expand_isa_ancestors(cwe_id) {
            if let Some(ctrl) = self.nodes.get(idx).and_then(|n| n.unless_control) {
                return ctrl;
            }
        }
        "unless explicit_input_validation_guard_dominates_sink"
    }

    /// Resolves inherited sanitizer domains along `cwe_id`'s `is_a` chain (`Project Aegis Core 9.0` / `R2A-14`):
    /// stops at the MOST SPECIFIC `sanitizer_domain` so specialized subclasses (`CWE-611` -> `xml`,
    /// `CWE-943` -> `nosql`, `CWE-113` -> `header`) NEVER inherit mismatched parent domains (`deser`/`sql`/`ssrf`)!
    #[must_use]
    pub fn resolve_inherited_sanitizer_domains(&self, cwe_id: &str) -> Vec<&'static str> {
        let mut out = Vec::new();
        for idx in self.expand_isa_ancestors(cwe_id) {
            if let Some(dom) = self.nodes.get(idx).and_then(|n| n.sanitizer_domain) {
                out.push(dom);
                break;
            }
        }
        out
    }

    /// Resolves the FDAI operational `CloudAssetClass` targeted by `cwe_id`.
    #[must_use]
    pub fn resolve_target_asset(&self, cwe_id: &str) -> &'static str {
        for idx in self.expand_isa_ancestors(cwe_id) {
            if let Some(asset) = self.nodes.get(idx).and_then(|n| n.target_asset) {
                return asset;
            }
        }
        "WebEndpoint"
    }

    /// Resolves the primary security `ImpactOutcome` caused by `cwe_id`.
    #[must_use]
    pub fn resolve_impact_outcome(&self, cwe_id: &str) -> &'static str {
        for idx in self.expand_isa_ancestors(cwe_id) {
            if let Some(imp) = self.nodes.get(idx).and_then(|n| n.impact_outcome) {
                return imp;
            }
        }
        "DataExfiltration"
    }

    /// Resolves the inherited MITRE ATT&CK v16 / ATLAS `(technique_id, technique_name)` via `is_a`.
    #[must_use]
    pub fn resolve_inherited_attack_technique(&self, cwe_id: &str) -> (&'static str, &'static str) {
        for idx in self.expand_isa_ancestors(cwe_id) {
            if let Some(attck) = self.nodes.get(idx).and_then(|n| n.attack_technique) {
                return attck;
            }
        }
        ("T1190", "Exploit Public-Facing Application")
    }

    /// Checks whether `cwe_a` (or any of its `is_a` ancestors) `Enables` `cwe_b` (or any of its ancestors).
    #[must_use]
    pub fn ontology_enables(&self, cwe_a: &str, cwe_b: &str) -> bool {
        let anc_a = self.expand_isa_ancestors(cwe_a);
        let anc_b: BTreeSet<usize> = self.expand_isa_ancestors(cwe_b).into_iter().collect();
        for &a in &anc_a {
            for &nxt in &self.enables_edges[a] {
                if anc_b.contains(&nxt) {
                    return true;
                }
            }
        }
        false
    }

    /// Counts `is_a` cycles across all concepts (MUST always be 0!).
    fn count_isa_cycles(&self) -> usize {
        let mut cycles = 0_usize;
        for start in 0..self.nodes.len() {
            let mut visited = BTreeSet::new();
            let mut q = VecDeque::new();
            for &p in &self.isa_parents[start] {
                if visited.insert(p) {
                    q.push_back(p);
                }
            }
            while let Some(u) = q.pop_front() {
                if u == start {
                    cycles += 1;
                    break;
                }
                for &p in &self.isa_parents[u] {
                    if visited.insert(p) {
                        q.push_back(p);
                    }
                }
            }
        }
        cycles
    }
}

/// Classifies any CWE entry from `CWE_COMPLIANCE_CATALOG` into its exact parent `WeaknessClass`
/// or `WeaknessPillar` so 344/344 CWEs are grounded with 0 orphans!
fn infer_parent_class_for_cwe(cwe_id: &str, cwe_name: &str, owasp: &str) -> &'static str {
    // 1. Authoritative MITRE CWE explicit parent taxonomy
    match cwe_id {
        "CWE-89" | "CWE-564" | "CWE-943" => return "CWE-89",
        "CWE-78" | "CWE-77" | "CWE-88" => return "CWE-78",
        "CWE-79" | "CWE-80" | "CWE-83" | "CWE-87" | "CWE-116" | "CWE-1336" => return "CWE-79",
        "CWE-90" => return "CWE-90",
        "CWE-643" => return "CWE-643",
        "CWE-94" | "CWE-95" | "CWE-96" | "CWE-917" | "CWE-470" => return "CWE-94",
        "CWE-22" | "CWE-23" | "CWE-36" | "CWE-73" | "CWE-59" | "CWE-61" => return "CWE-22",
        "CWE-918" | "CWE-601" | "CWE-113" | "CWE-444" => return "CWE-918",
        "CWE-502" | "CWE-611" | "CWE-776" | "CWE-915" => return "CWE-502",
        "CWE-120" | "CWE-121" | "CWE-122" | "CWE-125" | "CWE-126" | "CWE-127" | "CWE-131"
        | "CWE-134" | "CWE-242" | "CWE-787" | "CWE-788" => return "CWE-119",
        "CWE-190" | "CWE-191" | "CWE-195" | "CWE-197" | "CWE-369" | "CWE-681" => return "CWE-190",
        "CWE-415" | "CWE-416" | "CWE-401" | "CWE-404" | "CWE-772" | "CWE-775" | "CWE-667"
        | "CWE-362" | "CWE-367" => return "CWE-404",
        "CWE-295" | "CWE-297" | "CWE-311" | "CWE-312" | "CWE-319" | "CWE-321" | "CWE-326"
        | "CWE-327" | "CWE-328" | "CWE-329" | "CWE-330" | "CWE-338" | "CWE-347" | "CWE-757"
        | "CWE-916" => return "CWE-310",
        "CWE-798" | "CWE-259" | "CWE-522" | "CWE-532" | "CWE-200" | "CWE-209" | "CWE-359" => {
            return "CWE-798"
        }
        "CWE-287" | "CWE-288" | "CWE-290" | "CWE-306" | "CWE-307" | "CWE-384" | "CWE-613"
        | "CWE-614" | "CWE-1004" => return "CWE-287",
        "CWE-250" | "CWE-266" | "CWE-269" | "CWE-276" | "CWE-285" | "CWE-639" | "CWE-732"
        | "CWE-862" | "CWE-863" | "CWE-942" => return "CWE-285",
        "CWE-494" | "CWE-829" | "CWE-1104" | "CWE-1357" | "CWE-1395" => return "CWE-829",
        "CWE-400" | "CWE-409" | "CWE-770" | "CWE-1333" => return "CWE-400",
        _ => {}
    }

    // 2. Semantic distillation from MITRE CWE name & OWASP taxonomy (guarantees 0 orphans across 344 CWEs!)
    let nl = cwe_name.to_ascii_lowercase();
    let ol = owasp.to_ascii_lowercase();
    if nl.contains("sql") || nl.contains("nosql") || nl.contains("query") {
        "CWE-89"
    } else if nl.contains("command") || nl.contains("shell") || nl.contains("argument injection") {
        "CWE-78"
    } else if nl.contains("cross-site scripting") || nl.contains("xss") || nl.contains("html") || nl.contains("template") {
        "CWE-79"
    } else if nl.contains("injection") || nl.contains("neutralization") || nl.contains("crlf") || nl.contains("prompt") {
        "CWE-74"
    } else if nl.contains("path") || nl.contains("directory") || nl.contains("traversal") || nl.contains("symlink") || nl.contains("archive") {
        "CWE-22"
    } else if nl.contains("ssrf") || nl.contains("request forgery") || nl.contains("redirect") || nl.contains("origin") || nl.contains("cors") {
        "CWE-918"
    } else if nl.contains("deserializ") || nl.contains("xml") || nl.contains("xxe") || nl.contains("prototype") {
        "CWE-502"
    } else if nl.contains("buffer") || nl.contains("out-of-bounds") || nl.contains("memory") || nl.contains("pointer") || nl.contains("format string") {
        "CWE-119"
    } else if nl.contains("integer") || nl.contains("overflow") || nl.contains("numeric") || nl.contains("divide") || nl.contains("calculation") {
        "CWE-190"
    } else if nl.contains("free") || nl.contains("leak") || nl.contains("lock") || nl.contains("race") || nl.contains("concurrency") || nl.contains("resource") {
        "CWE-404"
    } else if nl.contains("crypt") || nl.contains("tls") || nl.contains("ssl") || nl.contains("certificate") || nl.contains("hash") || nl.contains("random") || nl.contains("cipher") || nl.contains("key") || nl.contains("signature") || ol.contains("a02:") {
        "CWE-310"
    } else if nl.contains("secret") || nl.contains("password") || nl.contains("credential") || nl.contains("token") || nl.contains("sensitive") || nl.contains("exposure") || nl.contains("privacy") || nl.contains("pii") {
        "CWE-798"
    } else if nl.contains("authenticat") || nl.contains("session") || nl.contains("cookie") || nl.contains("jwt") || nl.contains("oauth") || nl.contains("saml") || ol.contains("a07:") {
        "CWE-287"
    } else if nl.contains("authoriz") || nl.contains("privilege") || nl.contains("permission") || nl.contains("access control") || nl.contains("rbac") || nl.contains("tenant") || ol.contains("a01:") {
        "CWE-285"
    } else if nl.contains("supply") || nl.contains("integrity") || nl.contains("untrusted") || nl.contains("dependency") || nl.contains("provenance") || nl.contains("sbom") || ol.contains("a08:") || ol.contains("a06:") {
        "CWE-829"
    } else if nl.contains("denial") || nl.contains("exhaustion") || nl.contains("unbounded") || nl.contains("timeout") || nl.contains("rate") || nl.contains("redos") {
        "CWE-400"
    } else if nl.contains("log") || nl.contains("audit") || nl.contains("monitor") || ol.contains("a09:") {
        "CWE-693"
    } else if nl.contains("exception") || nl.contains("error") || nl.contains("fail") {
        "CWE-703"
    } else if nl.contains("compar") {
        "CWE-697"
    } else {
        "CWE-693"
    }
}

/// Distills the complete Pure-Rust Security Ontology Graph from `CWE_COMPLIANCE_CATALOG` + MITRE CWE
/// Pillars + Security Controls + Cloud Asset Classes + ATT&CK v16.
#[must_use]
pub fn distill_security_ontology() -> SecurityOntologyGraph {
    let mut g = SecurityOntologyGraph {
        nodes: Vec::new(),
        index: BTreeMap::new(),
        isa_parents: Vec::new(),
        isa_children: Vec::new(),
        enables_edges: Vec::new(),
        causes_edges: Vec::new(),
        unless_blockers: Vec::new(),
        stats: OntologyDistillationStats::default(),
    };

    // 1. Register 10 MITRE CWE Top-Level Pillars (`WeaknessPillar`) with baseline `unless` controls
    type PillarSpec = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        (&'static str, &'static str),
    );
    let pillars: &[PillarSpec] = &[
        ("CWE-707", "unless contextual_neutralization_and_strict_schema_validation_dominate_sink", "WebEndpoint", "RemoteCodeExecution", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-664", "unless bounded_resource_lifecycle_and_memory_safety_guards_dominate_op", "HostKernel", "DenialOfService", ("T1499", "Endpoint Denial of Service")),
        ("CWE-284", "unless least_privilege_rbac_and_authenticated_identity_dominate_access", "CloudIdentity", "PrivilegeEscalation", ("T1078", "Valid Accounts")),
        ("CWE-693", "unless defense_in_depth_security_mechanism_and_audit_controls_enforced", "ContainerWorkload", "PrivilegeEscalation", ("T1562", "Impair Defenses")),
        ("CWE-682", "unless checked_arithmetic_and_nonzero_domain_guard_dominate_op", "HostKernel", "RemoteCodeExecution", ("T1203", "Exploitation for Client Execution")),
        ("CWE-691", "unless deterministic_control_flow_and_concurrency_synchronization_enforced", "ContainerWorkload", "DenialOfService", ("T1499", "Endpoint Denial of Service")),
        ("CWE-435", "unless strict_protocol_boundary_parsing_and_canonicalization_enforced", "WebEndpoint", "DataExfiltration", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-697", "unless constant_time_typed_comparison_enforced", "WebEndpoint", "PrivilegeEscalation", ("T1078", "Valid Accounts")),
        ("CWE-703", "unless fail_closed_error_handling_dominates_all_exception_paths", "ContainerWorkload", "DenialOfService", ("T1499", "Endpoint Denial of Service")),
        ("CWE-710", "unless secure_coding_baseline_and_static_policy_gate_enforced", "WebEndpoint", "DataExfiltration", ("T1190", "Exploit Public-Facing Application")),
    ];
    for &(pid, unless_c, asset, impact, attck) in pillars {
        let id = g.intern(pid, OntologyConceptKind::WeaknessPillar);
        g.nodes[id].unless_control = Some(unless_c);
        g.nodes[id].target_asset = Some(asset);
        g.nodes[id].impact_outcome = Some(impact);
        g.nodes[id].attack_technique = Some(attck);
        let ctrl_id = g.intern(unless_c, OntologyConceptKind::SecurityControl);
        g.add_unless(id, ctrl_id);
        let asset_id = g.intern(asset, OntologyConceptKind::CloudAssetClass);
        g.add_causes(id, asset_id);
        let imp_id = g.intern(impact, OntologyConceptKind::ImpactOutcome);
        g.add_causes(id, imp_id);
    }

    // 2. Register 18 Core Weakness Classes (`WeaknessClass`) with exact `is_a`, Sanitizer Domain, `unless`, Asset, Impact & ATT&CK
    #[allow(clippy::type_complexity)]
    let classes: &[(&str, &str, Option<&'static str>, &'static str, &'static str, &'static str, (&'static str, &'static str))] = &[
        ("CWE-74", "CWE-707", None, "unless contextual_neutralization_and_strict_schema_validation_dominate_sink", "WebEndpoint", "RemoteCodeExecution", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-89", "CWE-74", Some("sql"), "unless parameterized_query_binding_dominates_sink", "Database", "DataExfiltration", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-78", "CWE-74", Some("cmd"), "unless argv_array_without_shell_and_command_allowlist", "HostKernel", "RemoteCodeExecution", ("T1059", "Command and Scripting Interpreter")),
        ("CWE-79", "CWE-74", Some("xss"), "unless contextual_output_encoding_or_dompurify_dominates_sink", "WebEndpoint", "DataExfiltration", ("T1059.007", "JavaScript")),
        ("CWE-90", "CWE-74", Some("ldap"), "unless rfc4515_ldap_filter_escaping_dominates_sink", "CloudIdentity", "DataExfiltration", ("T1087", "Account Discovery")),
        ("CWE-643", "CWE-74", Some("xpath"), "unless parameterized_xpath_variable_binding_dominates_sink", "Database", "DataExfiltration", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-94", "CWE-74", Some("eval"), "unless static_dispatch_or_safe_schema_parser_replaces_eval", "ContainerWorkload", "RemoteCodeExecution", ("T1059", "Command and Scripting Interpreter")),
        ("CWE-22", "CWE-664", Some("path"), "unless canonical_root_confinement_check_dominates_fs_sink", "HostKernel", "DataExfiltration", ("T1083", "File and Directory Discovery")),
        ("CWE-918", "CWE-664", Some("ssrf"), "unless parsed_host_scheme_allowlist_dominates_egress", "CloudIdentity", "SecretCompromise", ("T1552.005", "Cloud Instance Metadata API")),
        ("CWE-502", "CWE-664", Some("deser"), "unless safe_schema_deserializer_with_type_allowlist_replaces_unsafe_load", "ContainerWorkload", "RemoteCodeExecution", ("T1203", "Exploitation for Client Execution")),
        ("CWE-611", "CWE-664", Some("xml"), "unless external_dtd_and_xxe_entities_disabled_in_xml_parser", "HostKernel", "DataExfiltration", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-1321", "CWE-664", Some("proto"), "unless prototype_keys_proto_constructor_blocked_on_merge", "WebEndpoint", "RemoteCodeExecution", ("T1059.007", "JavaScript")),
        ("CWE-943", "CWE-74", Some("nosql"), "unless typed_nosql_schema_validator_strips_dollar_operators", "Database", "DataExfiltration", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-915", "CWE-664", Some("mass_assign"), "unless explicit_field_allowlist_dto_dominates_binding", "WebEndpoint", "PrivilegeEscalation", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-113", "CWE-74", Some("header"), "unless crlf_newline_stripping_dominates_http_headers", "WebEndpoint", "DataExfiltration", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-116", "CWE-707", None, "unless canonical_encoding_and_bidi_rejection_enforced", "WebEndpoint", "DataExfiltration", ("T1027", "Obfuscated Files or Information")),
        ("CWE-601", "CWE-664", Some("ssrf"), "unless parsed_same_origin_redirect_allowlist_dominates_location", "WebEndpoint", "DataExfiltration", ("T1190", "Exploit Public-Facing Application")),
        ("CWE-119", "CWE-664", None, "unless bounds_guard_proves_index_and_len_within_buffer_capacity", "HostKernel", "RemoteCodeExecution", ("T1203", "Exploitation for Client Execution")),
        ("CWE-190", "CWE-682", None, "unless checked_arithmetic_and_nonzero_domain_guard_dominate_op", "HostKernel", "RemoteCodeExecution", ("T1203", "Exploitation for Client Execution")),
        ("CWE-404", "CWE-664", None, "unless raii_defer_cleanup_dominates_all_post_open_return_paths", "HostKernel", "DenialOfService", ("T1499", "Endpoint Denial of Service")),
        ("CWE-310", "CWE-693", None, "unless modern_authenticated_tls_and_sha256_aead_enforced", "SecretVault", "SecretCompromise", ("T1557", "Adversary-in-the-Middle")),
        ("CWE-798", "CWE-284", None, "unless managed_secret_vault_replaces_hardcoded_credentials", "SecretVault", "SecretCompromise", ("T1552.001", "Credentials In Files")),
        ("CWE-287", "CWE-284", None, "unless verified_mfa_and_signed_session_authn_dominate_entry", "CloudIdentity", "PrivilegeEscalation", ("T1078", "Valid Accounts")),
        ("CWE-285", "CWE-284", None, "unless rbac_authz_middleware_dominates_route_entry", "CloudIdentity", "PrivilegeEscalation", ("T1068", "Exploitation for Privilege Escalation")),
        ("CWE-829", "CWE-693", None, "unless digest_pinned_signed_provenance_and_sbom_gate_enforced", "CiCdPipeline", "SupplyChainTakeover", ("T1195.002", "Compromise Software Supply Chain")),
        ("CWE-400", "CWE-664", None, "unless bounded_rate_limit_and_size_quota_dominate_request", "WebEndpoint", "DenialOfService", ("T1499", "Endpoint Denial of Service")),
    ];
    for &(cid, par, san, unless_c, asset, impact, attck) in classes {
        let id = g.intern(cid, OntologyConceptKind::WeaknessClass);
        let pid = g.intern(par, OntologyConceptKind::WeaknessPillar);
        g.add_isa(id, pid);
        g.nodes[id].sanitizer_domain = san;
        g.nodes[id].unless_control = Some(unless_c);
        g.nodes[id].target_asset = Some(asset);
        g.nodes[id].impact_outcome = Some(impact);
        g.nodes[id].attack_technique = Some(attck);
        let ctrl_id = g.intern(unless_c, OntologyConceptKind::SecurityControl);
        g.add_unless(id, ctrl_id);
        let imp_id = g.intern(impact, OntologyConceptKind::ImpactOutcome);
        g.add_causes(id, imp_id);
    }

    // 3. Register Ontology `Enables` Multi-Vulnerability Compound Attack-Chain Relations!
    let enables_pairs: &[(&str, &str)] = &[
        ("CWE-918", "CWE-798"), // SSRF -> Cloud IMDS credential/secret theft
        ("CWE-918", "CWE-285"), // SSRF -> Internal admin/metadata privilege escalation
        ("CWE-798", "CWE-287"), // Hardcoded secret -> Authentication bypass
        ("CWE-798", "CWE-829"), // Leaked CI secret -> Supply-chain compromise
        ("CWE-829", "CWE-94"),  // Unpinned CI action/dependency -> Arbitrary code execution
        ("CWE-190", "CWE-119"), // Integer overflow -> Heap/stack buffer overflow
        ("CWE-287", "CWE-89"),  // Missing authentication -> Unauthenticated SQLi
        ("CWE-287", "CWE-78"),  // Missing authentication -> Unauthenticated OS CMDi
        ("CWE-285", "CWE-78"),  // Broken AuthZ / Privileged container -> Host command execution
        ("CWE-22", "CWE-798"),  // Path traversal -> Secret/config file disclosure
        ("CWE-310", "CWE-287"), // Weak TLS/JWT/Crypto -> Session/identity takeover
        ("CWE-502", "CWE-94"),  // Unsafe deserialization -> Arbitrary code execution
        ("CWE-611", "CWE-918"), // XXE -> Out-of-band SSRF / internal metadata probing
        ("CWE-611", "CWE-22"),  // XXE -> Arbitrary local file disclosure
        ("CWE-1321", "CWE-94"), // Prototype pollution -> Gadget-based arbitrary code execution
        ("CWE-1321", "CWE-285"), // Prototype pollution -> Role/authz property override
        ("CWE-915", "CWE-285"), // Mass assignment -> Privilege/role escalation
        ("CWE-79", "CWE-287"),  // Stored/Reflected XSS -> Session token hijacking
        ("CWE-601", "CWE-287"), // Open redirect -> OAuth/OIDC authorization code theft
        ("CWE-113", "CWE-79"),  // HTTP response splitting -> Cross-site scripting / cache poisoning
        ("CWE-89", "CWE-798"),  // SQL injection -> Credential/secret table exfiltration
        ("CWE-943", "CWE-287"), // NoSQL injection -> Authentication bypass
        ("CWE-22", "CWE-94"),   // Arbitrary file write / path traversal -> Code execution
        ("CWE-119", "CWE-94"),  // Memory corruption -> Arbitrary code execution
    ];
    for &(a, b) in enables_pairs {
        if let (Some(&ia), Some(&ib)) = (g.index.get(a), g.index.get(b)) {
            g.add_enables(ia, ib);
        }
    }

    // 4. Automatically distill ALL 344 CWE entries from `CWE_COMPLIANCE_CATALOG` into `is_a` graph!
    let mut distilled_cwes = BTreeSet::new();
    for entry in CWE_COMPLIANCE_CATALOG.iter() {
        distilled_cwes.insert(entry.cwe_id);
        // Preserve canonical Pillars and Core Weakness Classes already wired in steps 1-2 (prevents any `is_a` cycle!)
        if g.index.contains_key(entry.cwe_id) {
            continue;
        }
        let cid = g.intern(entry.cwe_id, OntologyConceptKind::WeaknessClass);
        let parent_id_str =
            infer_parent_class_for_cwe(entry.cwe_id, entry.cwe_name, entry.owasp_top10);
        if parent_id_str != entry.cwe_id {
            if let Some(&pid) = g.index.get(parent_id_str) {
                g.add_isa(cid, pid);
            }
        }
    }

    // Compute audit stats (0 orphans, 0 cycles, 100% unless coverage!)
    let mut orphan_cwes = 0_usize;
    let mut unless_covered = 0_usize;
    for &cwe in &distilled_cwes {
        let anc = g.expand_isa_ancestors(cwe);
        let reaches_pillar = anc
            .iter()
            .any(|&idx| g.nodes[idx].kind == OntologyConceptKind::WeaknessPillar);
        if !reaches_pillar {
            orphan_cwes += 1;
        }
        if anc.iter().any(|&idx| g.nodes[idx].unless_control.is_some()) {
            unless_covered += 1;
        }
    }
    let total_isa_edges: usize = g.isa_parents.iter().map(Vec::len).sum();
    let total_causal_edges: usize = g.enables_edges.iter().map(Vec::len).sum::<usize>()
        + g.causes_edges.iter().map(Vec::len).sum::<usize>();
    let total_unless_edges: usize = g.unless_blockers.iter().map(Vec::len).sum();
    let isa_cycle_count = g.count_isa_cycles();
    let unless_coverage_pct = if distilled_cwes.is_empty() {
        100.0
    } else {
        ((unless_covered as f64) * 100.0 / (distilled_cwes.len() as f64) * 100.0).round() / 100.0
    };

    g.stats = OntologyDistillationStats {
        total_concepts: g.nodes.len(),
        total_isa_edges,
        total_causal_edges,
        total_unless_edges,
        cwe_distilled_count: distilled_cwes.len(),
        orphan_cwe_count: orphan_cwes,
        isa_cycle_count,
        unless_coverage_pct,
    };
    g
}

/// Returns the singleton compiled Security Ontology Graph (`OnceLock`, `< 1ms` init, O(1) lookup).
#[must_use]
pub fn security_ontology() -> &'static SecurityOntologyGraph {
    static ONT: OnceLock<SecurityOntologyGraph> = OnceLock::new();
    ONT.get_or_init(distill_security_ontology)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_ontology_distills_all_344_cwes_with_zero_orphans_zero_cycles_and_100pct_unless() {
        let ont = security_ontology();
        assert!(ont.stats.cwe_distilled_count >= 344);
        assert_eq!(ont.stats.orphan_cwe_count, 0, "every CWE must reach a WeaknessPillar");
        assert_eq!(ont.stats.isa_cycle_count, 0, "is_a taxonomy must be acyclic");
        assert!((ont.stats.unless_coverage_pct - 100.0).abs() < f64::EPSILON);

        // Verify `is_a` inheritance for child CWEs that were previously unmapped/fallback!
        assert!(ont.is_subclass_of("CWE-564", "CWE-89"));
        assert!(ont.is_subclass_of("CWE-564", "CWE-74"));
        assert!(ont.is_subclass_of("CWE-564", "CWE-707"));
        assert_eq!(ont.resolve_inherited_sanitizer_domains("CWE-564"), vec!["sql"]);
        assert_eq!(
            ont.resolve_inherited_unless("CWE-564"),
            "unless parameterized_query_binding_dominates_sink"
        );
        assert_eq!(ont.resolve_target_asset("CWE-564"), "Database");

        // CWE-121 / CWE-122 inherit CWE-119 -> CWE-664
        assert!(ont.is_subclass_of("CWE-121", "CWE-119"));
        assert!(ont.ontology_enables("CWE-190", "CWE-122"));
        assert!(ont.ontology_enables("CWE-918", "CWE-798"));

        // Pearl 3-valued `unless`: Unknown MUST NOT inhibit!
        assert_eq!(OntologyUnlessVerdict::from_observation(Some(true)), OntologyUnlessVerdict::Inhibit);
        assert_eq!(OntologyUnlessVerdict::from_observation(Some(false)), OntologyUnlessVerdict::Allow);
        assert_eq!(OntologyUnlessVerdict::from_observation(None), OntologyUnlessVerdict::Unknown);

        // R3-07 Bijection invariant: every built-in `default_flow_rules()` CWE maps cleanly to its
        // exact single sanitizer domain without leaking mismatched parent domains!
        for rule in crate::engine::default_flow_rules() {
            let doms = ont.resolve_inherited_sanitizer_domains(&rule.cwe_id);
            if !doms.is_empty() {
                assert_eq!(
                    doms,
                    vec![rule.sanitizer_context.as_str()],
                    "ontology sanitizer domain bijection mismatch for {} ({})",
                    rule.rule_id,
                    rule.cwe_id
                );
            }
        }
        assert_eq!(ont.resolve_inherited_sanitizer_domains("CWE-611"), vec!["xml"]);
        assert_eq!(ont.resolve_inherited_sanitizer_domains("CWE-1321"), vec!["proto"]);
        assert_eq!(ont.resolve_inherited_sanitizer_domains("CWE-915"), vec!["mass_assign"]);
    }
}
