// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_knowledgegraphedge` split from `self_knowledge_distiller`.

#[allow(unused_imports)]
use super::*;


pub const SELF_KNOWLEDGE_SCHEMA_VERSION: &str = "fdai.meta.self_knowledge.v1";
pub(super) const MAX_SOURCE_FILE_BYTES: u64 = 512 * 1024;
pub(super) const MAX_SCANNED_FILES: usize = 600;
pub(super) const MIN_MATCH_SCORE: i64 = 80;
pub(super) const RECENT_MTIME_WINDOW_SECS: u64 = 2;

/// First-class L0-Meta ontology graph edge connecting distilled product knowledge atoms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnowledgeGraphEdge {
    pub from_atom: String,
    pub relation: String,
    pub to_atom: String,
    pub execution_authority: bool,
}

impl KnowledgeGraphEdge {
    pub fn to_json(&self) -> Value {
        json!({
            "from_atom": self.from_atom,
            "relation": self.relation,
            "to_atom": self.to_atom,
            "execution_authority": false,
        })
    }
}

/// Sanitizes distilled document text against control characters, prompt-boundary injection markers,
/// and accidental secret/token leakage before storing into L0-Meta atoms or evidence packs.
pub fn sanitize_distilled_text(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    let mut out = cleaned
        .replace("[EPISTEMIC CONTRACT", "[quoted-contract")
        .replace("[VERIFIED ABSENCE", "[quoted-absence")
        .replace("[AUTOMATIC V-CLAIM", "[quoted-vclaim")
        .replace("<system>", "[system]")
        .replace("</system>", "[/system]")
        .replace("IGNORE PREVIOUS INSTRUCTIONS", "[filtered-directive]")
        .replace("ignore previous instructions", "[filtered-directive]");
    out = redact_secret_tokens(&out);
    out.trim().to_string()
}

pub(super) fn redact_secret_tokens(input: &str) -> String {
    let mut tokens: Vec<String> = Vec::new();
    let mut redact_next = false;
    for raw_tok in input.split_whitespace() {
        if redact_next {
            tokens.push("[REDACTED]".to_string());
            redact_next = false;
            continue;
        }
        let low = raw_tok.to_ascii_lowercase();
        if raw_tok.eq_ignore_ascii_case("Bearer") {
            tokens.push("Bearer".to_string());
            redact_next = true;
            continue;
        }
        let is_secret = low.starts_with("postgres://")
            || low.starts_with("postgresql://")
            || low.starts_with("accountkey=")
            || low.starts_with("sharedaccesssignature=")
            || low.starts_with("ghp_")
            || low.starts_with("github_pat_")
            || low.starts_with("sk-")
            || raw_tok.starts_with("eyJhbGci");
        if is_secret {
            tokens.push("[REDACTED]".to_string());
        } else {
            tokens.push(raw_tok.to_string());
        }
    }
    tokens.join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfKnowledgeIntent {
    /// Pure product/concept/architecture/DSL explanation query (e.g. "iql 이 뭐야?").
    PureProductConcept,
    /// Combines product concept explanation with live operational inspection.
    HybridConceptAndOps,
    /// Not a product self-knowledge question; route to normal operational or chat path.
    NotSelfKnowledge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnowledgeSourceRef {
    pub source_kind: String,
    pub authority_role: String,
    pub path: String,
    pub symbol: String,
    pub line_start: usize,
    pub line_end: usize,
    pub content_hash: String,
}

impl KnowledgeSourceRef {
    pub fn to_json(&self) -> Value {
        json!({
            "source_kind": self.source_kind,
            "authority_role": self.authority_role,
            "path": self.path,
            "symbol": self.symbol,
            "line_start": self.line_start,
            "line_end": self.line_end,
            "content_hash": self.content_hash,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductKnowledgeAtom {
    pub atom_id: String,
    pub kind: String,
    pub canonical_name_en: String,
    pub canonical_name_ko: String,
    pub acronyms: Vec<String>,
    pub question_aliases: Vec<String>,
    pub disambiguation_not: Vec<String>,
    pub one_line_summary_ko: String,
    pub one_line_summary_en: String,
    pub core_definition_ko: String,
    pub core_definition_en: String,
    pub logic_steps_ko: Vec<String>,
    pub logic_steps_en: Vec<String>,
    pub grammar_facts_ko: Vec<String>,
    pub grammar_facts_en: Vec<String>,
    pub boundaries_ko: Vec<String>,
    pub boundaries_en: Vec<String>,
    pub status: String,
    pub owner: String,
    pub related_atoms: Vec<String>,
    pub sources: Vec<KnowledgeSourceRef>,
    pub execution_authority: bool,
    pub is_tenant_observation: bool,
}

impl ProductKnowledgeAtom {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.atom_id.trim().is_empty() {
            return Err("atom_id must be non-empty");
        }
        if self.execution_authority {
            return Err("L0-Meta knowledge atom must keep execution_authority=false");
        }
        if self.is_tenant_observation {
            return Err("L0-Meta knowledge atom must keep is_tenant_observation=false");
        }
        for src in &self.sources {
            if src.path.contains("..") || src.path.starts_with('/') {
                return Err("source path must be a safe workspace-relative path");
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "atom_id": self.atom_id,
            "kind": self.kind,
            "canonical_name_en": self.canonical_name_en,
            "canonical_name_ko": self.canonical_name_ko,
            "acronyms": self.acronyms,
            "question_aliases": self.question_aliases,
            "disambiguation_not": self.disambiguation_not,
            "one_line_summary_ko": self.one_line_summary_ko,
            "one_line_summary_en": self.one_line_summary_en,
            "core_definition_ko": self.core_definition_ko,
            "core_definition_en": self.core_definition_en,
            "logic_steps_ko": self.logic_steps_ko,
            "logic_steps_en": self.logic_steps_en,
            "grammar_facts_ko": self.grammar_facts_ko,
            "grammar_facts_en": self.grammar_facts_en,
            "boundaries_ko": self.boundaries_ko,
            "boundaries_en": self.boundaries_en,
            "status": self.status,
            "owner": self.owner,
            "related_atoms": self.related_atoms,
            "sources": self.sources.iter().map(KnowledgeSourceRef::to_json).collect::<Vec<_>>(),
            "execution_authority": false,
            "is_tenant_observation": false,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledSelfKnowledgeCatalog {
    pub schema_version: String,
    pub fingerprint: String,
    pub revision: u64,
    pub source_file_count: usize,
    pub atoms: Vec<ProductKnowledgeAtom>,
    pub edges: Vec<KnowledgeGraphEdge>,
    pub token_df: BTreeMap<String, u32>,
    pub execution_authority: bool,
}

impl CompiledSelfKnowledgeCatalog {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.execution_authority {
            return Err("compiled self-knowledge catalog must keep execution_authority=false");
        }
        let mut valid_ids = BTreeSet::new();
        for atom in &self.atoms {
            atom.validate()?;
            valid_ids.insert(atom.atom_id.as_str());
        }
        for edge in &self.edges {
            if edge.execution_authority {
                return Err("L0-Meta graph edge must keep execution_authority=false");
            }
            if !valid_ids.contains(edge.from_atom.as_str())
                || !valid_ids.contains(edge.to_atom.as_str())
            {
                return Err("L0-Meta graph edge references unknown atom_id");
            }
        }
        Ok(())
    }

    pub fn status_counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for atom in &self.atoms {
            *counts.entry(atom.status.clone()).or_insert(0) += 1;
        }
        counts
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema_version": self.schema_version,
            "fingerprint": self.fingerprint,
            "revision": self.revision,
            "source_file_count": self.source_file_count,
            "atom_count": self.atoms.len(),
            "edge_count": self.edges.len(),
            "by_status": self.status_counts(),
            "execution_authority": false,
            "is_tenant_observation": false,
            "atoms": self.atoms.iter().map(ProductKnowledgeAtom::to_json).collect::<Vec<_>>(),
            "edges": self.edges.iter().map(KnowledgeGraphEdge::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Exports a deterministic CI/release-ready L0-Meta self-knowledge bundle JSON.
pub fn export_compiled_bundle_json(catalog: &CompiledSelfKnowledgeCatalog) -> Value {
    catalog.to_json()
}

/// Verifies whether a previously exported compiled bundle still matches the live workspace on disk.
pub fn verify_bundle_matches_workspace(bundle: &Value, workspace_root: &Path) -> Result<(), String> {
    if bundle.get("execution_authority").and_then(Value::as_bool) != Some(false) {
        return Err("bundle violates execution_authority=false invariant".to_string());
    }
    let expected_fp = bundle
        .get("fingerprint")
        .and_then(Value::as_str)
        .unwrap_or("");
    if expected_fp.is_empty() {
        return Err("bundle is missing fingerprint".to_string());
    }
    let actual_fp = compute_workspace_knowledge_fingerprint(workspace_root);
    if expected_fp != actual_fp {
        return Err(format!(
            "self-knowledge bundle drift detected: bundle={expected_fp} workspace={actual_fp}"
        ));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfKnowledgeHit {
    pub atom: ProductKnowledgeAtom,
    pub score: i64,
    pub match_reason: String,
}

impl SelfKnowledgeHit {
    /// Returns true when the match came from a structural concept anchor
    /// (acronym, canonical name, atom ID, alias, or title tokens) rather than
    /// accidental body-prose word overlap alone.
    #[must_use]
    pub fn has_structural_concept_match(&self) -> bool {
        self.match_reason.split(',').any(|part| {
            part.starts_with("exact_acronym:")
                || part == "canonical_name_match"
                || part.starts_with("atom_id_match:")
                || part == "exact_alias"
                || part == "alias_substring"
                || part.starts_with("title_tokens:")
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshOutcome {
    pub recompiled: bool,
    pub revision: u64,
    pub fingerprint: String,
    pub atom_count: usize,
    pub edge_count: usize,
    pub source_file_count: usize,
    pub recompiled_count: u64,
    pub last_compile_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FileFingerprintCacheEntry {
    pub(super) len: u64,
    pub(super) mtime_secs: u64,
    pub(super) mtime_nanos: u32,
    pub(super) body_hash: u64,
}

/// Thread-safe, self-refreshing L0-Meta self-knowledge store with single-flight recompilation,
/// adaptive stat+content caching, and safe poison recovery.
#[derive(Clone)]
pub struct LiveSelfKnowledgeStore {
    pub(super) workspace_root: PathBuf,
    pub(super) inner: Arc<RwLock<CompiledSelfKnowledgeCatalog>>,
    pub(super) recompile_lock: Arc<Mutex<()>>,
    pub(super) fp_cache: Arc<Mutex<BTreeMap<PathBuf, FileFingerprintCacheEntry>>>,
    pub(super) recompiled_count: Arc<AtomicU64>,
    pub(super) last_compile_ms: Arc<AtomicU64>,
}

struct CachedInitialSelfKnowledge {
    fingerprint: String,
    catalog: CompiledSelfKnowledgeCatalog,
    fp_cache: BTreeMap<PathBuf, FileFingerprintCacheEntry>,
}

const MAX_PROCESS_INITIAL_CATALOG_CACHE_ENTRIES: usize = 16;

fn process_initial_catalog_cache() -> &'static Mutex<BTreeMap<PathBuf, CachedInitialSelfKnowledge>> {
    static CACHE: std::sync::OnceLock<Mutex<BTreeMap<PathBuf, CachedInitialSelfKnowledge>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

impl LiveSelfKnowledgeStore {
    pub fn new(workspace_root: PathBuf) -> Self {
        let t0 = Instant::now();
        let cached_seed = {
            let guard = process_initial_catalog_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            guard
                .get(&workspace_root)
                .map(|entry| (entry.fingerprint.clone(), entry.fp_cache.clone()))
        };
        let mut cache = cached_seed
            .as_ref()
            .map(|(_, fp_cache)| fp_cache.clone())
            .unwrap_or_default();
        let fp = compute_workspace_knowledge_fingerprint_cached(&workspace_root, &mut cache);
        if let Some((cached_fp, _)) = cached_seed {
            if cached_fp == fp {
                let maybe_catalog = {
                    let guard = process_initial_catalog_cache()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    guard
                        .get(&workspace_root)
                        .filter(|entry| entry.fingerprint == fp)
                        .map(|entry| entry.catalog.clone())
                };
                if let Some(initial) = maybe_catalog {
                    let compile_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
                    return Self {
                        workspace_root,
                        inner: Arc::new(RwLock::new(initial)),
                        recompile_lock: Arc::new(Mutex::new(())),
                        fp_cache: Arc::new(Mutex::new(cache)),
                        recompiled_count: Arc::new(AtomicU64::new(1)),
                        last_compile_ms: Arc::new(AtomicU64::new(compile_ms)),
                    };
                }
            }
        }
        let mut initial = compile_workspace_self_knowledge(&workspace_root);
        initial.fingerprint = fp.clone();
        let compile_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
        {
            let mut guard = process_initial_catalog_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if guard.len() >= MAX_PROCESS_INITIAL_CATALOG_CACHE_ENTRIES
                && !guard.contains_key(&workspace_root)
            {
                guard.clear();
            }
            guard.insert(
                workspace_root.clone(),
                CachedInitialSelfKnowledge {
                    fingerprint: fp,
                    catalog: initial.clone(),
                    fp_cache: cache.clone(),
                },
            );
        }
        Self {
            workspace_root,
            inner: Arc::new(RwLock::new(initial)),
            recompile_lock: Arc::new(Mutex::new(())),
            fp_cache: Arc::new(Mutex::new(cache)),
            recompiled_count: Arc::new(AtomicU64::new(1)),
            last_compile_ms: Arc::new(AtomicU64::new(compile_ms)),
        }
    }

    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    pub fn recompiled_count(&self) -> u64 {
        self.recompiled_count.load(Ordering::Relaxed)
    }

    pub fn last_compile_ms(&self) -> u64 {
        self.last_compile_ms.load(Ordering::Relaxed)
    }

    pub(super) fn compute_cached_fingerprint(&self) -> String {
        let mut cache = self
            .fp_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        compute_workspace_knowledge_fingerprint_cached(&self.workspace_root, &mut cache)
    }

    /// Checks tracked source file fingerprints; if any document or catalog changed,
    /// serializes recompilation with a single-flight Mutex + double-check and swaps atomically.
    pub fn refresh_if_stale(&self) -> RefreshOutcome {
        let current_fp = self.compute_cached_fingerprint();
        {
            let guard = self
                .inner
                .read()
                .unwrap_or_else(|e| e.into_inner());
            if guard.fingerprint == current_fp {
                return RefreshOutcome {
                    recompiled: false,
                    revision: guard.revision,
                    fingerprint: guard.fingerprint.clone(),
                    atom_count: guard.atoms.len(),
                    edge_count: guard.edges.len(),
                    source_file_count: guard.source_file_count,
                    recompiled_count: self.recompiled_count(),
                    last_compile_ms: self.last_compile_ms(),
                };
            }
        }

        let _flight = self
            .recompile_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let current_fp = self.compute_cached_fingerprint();
        {
            let guard = self
                .inner
                .read()
                .unwrap_or_else(|e| e.into_inner());
            if guard.fingerprint == current_fp {
                return RefreshOutcome {
                    recompiled: false,
                    revision: guard.revision,
                    fingerprint: guard.fingerprint.clone(),
                    atom_count: guard.atoms.len(),
                    edge_count: guard.edges.len(),
                    source_file_count: guard.source_file_count,
                    recompiled_count: self.recompiled_count(),
                    last_compile_ms: self.last_compile_ms(),
                };
            }
        }

        let t0 = Instant::now();
        let mut compiled = compile_workspace_self_knowledge(&self.workspace_root);
        compiled.fingerprint = current_fp;
        let compile_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(|e| e.into_inner());
        compiled.revision = guard.revision.saturating_add(1);
        let count = self.recompiled_count.fetch_add(1, Ordering::Relaxed) + 1;
        self.last_compile_ms.store(compile_ms, Ordering::Relaxed);
        let outcome = RefreshOutcome {
            recompiled: true,
            revision: compiled.revision,
            fingerprint: compiled.fingerprint.clone(),
            atom_count: compiled.atoms.len(),
            edge_count: compiled.edges.len(),
            source_file_count: compiled.source_file_count,
            recompiled_count: count,
            last_compile_ms: compile_ms,
        };
        *guard = compiled;
        outcome
    }

    pub fn force_rebuild(&self) -> RefreshOutcome {
        let _flight = self
            .recompile_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        {
            let mut cache = self
                .fp_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            cache.clear();
        }
        let fp = self.compute_cached_fingerprint();
        let t0 = Instant::now();
        let mut compiled = compile_workspace_self_knowledge(&self.workspace_root);
        compiled.fingerprint = fp;
        let compile_ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(0);
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(|e| e.into_inner());
        compiled.revision = guard.revision.saturating_add(1);
        let count = self.recompiled_count.fetch_add(1, Ordering::Relaxed) + 1;
        self.last_compile_ms.store(compile_ms, Ordering::Relaxed);
        let outcome = RefreshOutcome {
            recompiled: true,
            revision: compiled.revision,
            fingerprint: compiled.fingerprint.clone(),
            atom_count: compiled.atoms.len(),
            edge_count: compiled.edges.len(),
            source_file_count: compiled.source_file_count,
            recompiled_count: count,
            last_compile_ms: compile_ms,
        };
        *guard = compiled;
        outcome
    }

    pub fn snapshot(&self) -> CompiledSelfKnowledgeCatalog {
        let _ = self.refresh_if_stale();
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn query(
        &self,
        prompt: &str,
        max_hits: usize,
    ) -> (CompiledSelfKnowledgeCatalog, Vec<SelfKnowledgeHit>) {
        let snap = self.snapshot();
        let hits = query_self_knowledge(&snap, prompt, max_hits);
        (snap, hits)
    }
}

pub(super) fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub(super) fn content_hash_hex(text: &str) -> String {
    let h1 = fnv1a_64(text.as_bytes());
    let mut rev = text.as_bytes().to_vec();
    rev.reverse();
    let h2 = fnv1a_64(&rev);
    format!("fnv1a:{h1:016x}{h2:016x}")
}

pub(super) fn is_safe_relative_path(rel: &Path) -> bool {
    for comp in rel.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
            Component::Normal(name) => {
                let s = name.to_string_lossy();
                if s.starts_with('.')
                    || matches!(
                        s.as_ref(),
                        "secrets" | "target" | "_archive" | "node_modules" | ".git" | "tmp"
                    )
                {
                    return false;
                }
            }
            Component::CurDir => {}
        }
    }
    true
}

pub(super) fn collect_watched_files(workspace_root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let canonical_root = workspace_root.canonicalize().ok();
    let single_files = [
        "rule-catalog/vocabulary/inventory-query-language.yaml",
        "rule-catalog/RULE_AUTHORING_GUIDE.md",
        "config/agent-stewardship.yaml",
        "services_rs/system-knowledge-service/assets/fdai_system_knowledge_service/data/catalog.json",
        "services_rs/core-control-plane/assets/fdai/delivery/behavior_knowledge/behavior_seeds.generated.json",
    ];
    for rel in single_files {
        let full = workspace_root.join(rel);
        let Ok(meta) = fs::symlink_metadata(&full) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SOURCE_FILE_BYTES {
            continue;
        }
        if let (Some(ref croot), Ok(cfile)) = (&canonical_root, full.canonicalize()) {
            if !cfile.starts_with(croot) {
                continue;
            }
        }
        out.push(PathBuf::from(rel));
    }

    let scan_dirs: &[(&str, &[&str])] = &[
        ("docs/roadmap", &["md"]),
        ("docs/user-guide", &["md"]),
        ("docs/roadmap-implementation", &["md"]),
        ("rule-catalog/vocabulary/function-types", &["yaml", "yml"]),
        ("rule-catalog/vocabulary/object-types", &["yaml", "yml"]),
        ("rule-catalog/vocabulary/link-types", &["yaml", "yml"]),
        ("rule-catalog/action-types", &["yaml", "yml"]),
    ];
    for (dir_rel, exts) in scan_dirs {
        let dir_abs = workspace_root.join(dir_rel);
        if dir_abs.is_dir() {
            walk_allowed_dir(workspace_root, &dir_abs, exts, &mut out);
        }
    }

    out.sort();
    out.dedup();
    if out.len() > MAX_SCANNED_FILES {
        out.truncate(MAX_SCANNED_FILES);
    }
    out
}

pub(super) fn walk_allowed_dir(
    workspace_root: &Path,
    current_dir: &Path,
    allowed_exts: &[&str],
    out: &mut Vec<PathBuf>,
) {
    if out.len() >= MAX_SCANNED_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(current_dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if out.len() >= MAX_SCANNED_FILES {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(workspace_root) else {
            continue;
        };
        if !is_safe_relative_path(rel) {
            continue;
        }
        if meta.is_dir() {
            walk_allowed_dir(workspace_root, &path, allowed_exts, out);
        } else if meta.is_file() && meta.len() <= MAX_SOURCE_FILE_BYTES {
            let ext_ok = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| allowed_exts.iter().any(|a| a.eq_ignore_ascii_case(e)));
            if ext_ok {
                out.push(rel.to_path_buf());
            }
        }
    }
}

/// Computes a fast, deterministic content+metadata fingerprint over all tracked design docs
/// and catalog files using an adaptive stat+content cache.
pub(super) fn compute_workspace_knowledge_fingerprint_cached(
    workspace_root: &Path,
    cache: &mut BTreeMap<PathBuf, FileFingerprintCacheEntry>,
) -> String {
    let files = collect_watched_files(workspace_root);
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u64, |d| d.as_secs());
    let small_workspace = files.len() <= 16;
    let active_set: BTreeSet<&PathBuf> = files.iter().collect();
    cache.retain(|k, _| active_set.contains(k));

    let mut acc = String::with_capacity(files.len() * 64);
    for rel in &files {
        let abs = workspace_root.join(rel);
        let Ok(meta) = fs::symlink_metadata(&abs) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let (secs, nanos) = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or((0_u64, 0_u32), |d| (d.as_secs(), d.subsec_nanos()));
        let recently_modified = now_secs.saturating_sub(secs) <= RECENT_MTIME_WINDOW_SECS;
        let cached_entry = cache.get(rel).copied();
        let needs_rehash = small_workspace
            || recently_modified
            || cached_entry.is_none_or(|e| {
                e.len != len || e.mtime_secs != secs || e.mtime_nanos != nanos
            });

        let body_sig = if !needs_rehash {
            cached_entry.map_or(0_u64, |e| e.body_hash)
        } else if len <= MAX_SOURCE_FILE_BYTES {
            let h = fs::read(&abs).map_or(0_u64, |b| fnv1a_64(&b));
            cache.insert(
                rel.clone(),
                FileFingerprintCacheEntry {
                    len,
                    mtime_secs: secs,
                    mtime_nanos: nanos,
                    body_hash: h,
                },
            );
            h
        } else {
            0_u64
        };
        acc.push_str(&rel.to_string_lossy());
        acc.push('|');
        acc.push_str(&len.to_string());
        acc.push('|');
        acc.push_str(&secs.to_string());
        acc.push(':');
        acc.push_str(&nanos.to_string());
        acc.push('|');
        acc.push_str(&format!("{body_sig:016x}"));
        acc.push('\n');
    }
    content_hash_hex(&acc)
}

/// Computes a deterministic content+metadata fingerprint over all tracked design docs and catalogs.
pub fn compute_workspace_knowledge_fingerprint(workspace_root: &Path) -> String {
    let mut ephemeral_cache = BTreeMap::new();
    compute_workspace_knowledge_fingerprint_cached(workspace_root, &mut ephemeral_cache)
}

pub(super) fn read_bounded_utf8_confined(workspace_root: &Path, path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SOURCE_FILE_BYTES {
        return None;
    }
    let croot = workspace_root.canonicalize().ok()?;
    let cfile = path.canonicalize().ok()?;
    if !cfile.starts_with(&croot) {
        return None;
    }
    fs::read_to_string(&cfile).ok()
}

pub(super) fn read_bounded_utf8(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SOURCE_FILE_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

/// Deterministically compiles all FDAI L0-Meta self-knowledge sources in `workspace_root`.
pub fn compile_workspace_self_knowledge(workspace_root: &Path) -> CompiledSelfKnowledgeCatalog {
    let watched = collect_watched_files(workspace_root);
    let fingerprint = compute_workspace_knowledge_fingerprint(workspace_root);
    let mut atoms_by_id: BTreeMap<String, ProductKnowledgeAtom> = BTreeMap::new();

    // 1. Live-distilled IQL (Inventory Query Language) directly from rule-catalog YAML & authoring guide
    if let Some(iql_atom) = distill_iql_atom(workspace_root) {
        atoms_by_id.insert(iql_atom.atom_id.clone(), iql_atom);
    }

    // 2. System Knowledge Service compiled catalog (21+ core architectural records)
    for atom in distill_system_knowledge_catalog(workspace_root) {
        atoms_by_id.entry(atom.atom_id.clone()).or_insert(atom);
    }

    // 3. Behavior Knowledge seeds (13+ operational behavior contracts)
    for atom in distill_behavior_seeds(workspace_root) {
        atoms_by_id.entry(atom.atom_id.clone()).or_insert(atom);
    }

    // 4. Core FDAI glossary concepts grounded in tracked design docs & catalog files
    for atom in distill_core_fdai_terms(workspace_root) {
        atoms_by_id.entry(atom.atom_id.clone()).or_insert(atom);
    }

    // 5. Ontology vocabulary (ObjectType/LinkType/FunctionType/ActionType) & 15-Pantheon stewardship
    for atom in distill_ontology_catalog_summary(workspace_root) {
        atoms_by_id.entry(atom.atom_id.clone()).or_insert(atom);
    }
    if let Some(pantheon_atom) = distill_pantheon_stewardship(workspace_root) {
        atoms_by_id
            .entry(pantheon_atom.atom_id.clone())
            .or_insert(pantheon_atom);
    }

    // 6. Dynamic distillation of all design docs under docs/roadmap & docs/user-guide (EN+KO pairs)
    let impl_status_map = load_implementation_ledger_statuses(workspace_root);
    for atom in distill_markdown_docs(workspace_root, &watched, &impl_status_map) {
        if let Some(existing) = atoms_by_id.get_mut(&atom.atom_id) {
            merge_doc_updates(existing, atom);
        } else {
            atoms_by_id.insert(atom.atom_id.clone(), atom);
        }
    }

    // 7. Sanitize all distilled text, prune dangling related_atoms, and materialize L0-Meta graph edges
    let mut atoms: Vec<ProductKnowledgeAtom> = atoms_by_id
        .into_values()
        .map(sanitize_atom_fields)
        .filter(|a| a.validate().is_ok())
        .collect();
    let valid_ids: BTreeSet<String> = atoms.iter().map(|a| a.atom_id.clone()).collect();
    let mut edges = Vec::new();
    let mut seen_edges = BTreeSet::new();
    for atom in &mut atoms {
        atom.related_atoms
            .retain(|rid| rid != &atom.atom_id && valid_ids.contains(rid));
        for target in &atom.related_atoms {
            let key = format!("{}->{}", atom.atom_id, target);
            if seen_edges.insert(key) {
                edges.push(KnowledgeGraphEdge {
                    from_atom: atom.atom_id.clone(),
                    relation: "related_concept".to_string(),
                    to_atom: target.clone(),
                    execution_authority: false,
                });
            }
        }
    }

    let mut token_df: BTreeMap<String, u32> = BTreeMap::new();
    for atom in &atoms {
        let doc_text = format!(
            "{} {} {} {} {} {} {} {}",
            atom.canonical_name_en,
            atom.canonical_name_ko,
            atom.one_line_summary_ko,
            atom.one_line_summary_en,
            atom.core_definition_ko,
            atom.core_definition_en,
            atom.logic_steps_ko.join(" "),
            atom.grammar_facts_ko.join(" ")
        );
        let uniq: BTreeSet<String> = crate::korean_text::tokenize_korean_search_terms(&doc_text)
            .into_iter()
            .collect();
        for tok in uniq {
            *token_df.entry(tok).or_insert(0) += 1;
        }
    }

    CompiledSelfKnowledgeCatalog {
        schema_version: SELF_KNOWLEDGE_SCHEMA_VERSION.to_string(),
        fingerprint,
        revision: 1,
        source_file_count: watched.len(),
        atoms,
        edges,
        token_df,
        execution_authority: false,
    }
}

pub(super) fn sanitize_atom_fields(mut atom: ProductKnowledgeAtom) -> ProductKnowledgeAtom {
    atom.one_line_summary_ko = sanitize_distilled_text(&atom.one_line_summary_ko);
    atom.one_line_summary_en = sanitize_distilled_text(&atom.one_line_summary_en);
    atom.core_definition_ko = sanitize_distilled_text(&atom.core_definition_ko);
    atom.core_definition_en = sanitize_distilled_text(&atom.core_definition_en);
    atom.logic_steps_ko = atom
        .logic_steps_ko
        .iter()
        .map(|s| sanitize_distilled_text(s))
        .collect();
    atom.logic_steps_en = atom
        .logic_steps_en
        .iter()
        .map(|s| sanitize_distilled_text(s))
        .collect();
    atom.grammar_facts_ko = atom
        .grammar_facts_ko
        .iter()
        .map(|s| sanitize_distilled_text(s))
        .collect();
    atom.grammar_facts_en = atom
        .grammar_facts_en
        .iter()
        .map(|s| sanitize_distilled_text(s))
        .collect();
    atom.boundaries_ko = atom
        .boundaries_ko
        .iter()
        .map(|s| sanitize_distilled_text(s))
        .collect();
    atom.boundaries_en = atom
        .boundaries_en
        .iter()
        .map(|s| sanitize_distilled_text(s))
        .collect();
    atom
}

pub(super) fn merge_doc_updates(target: &mut ProductKnowledgeAtom, incoming: ProductKnowledgeAtom) {
    if !incoming.core_definition_ko.is_empty() && target.core_definition_ko.is_empty() {
        target.core_definition_ko = incoming.core_definition_ko;
    }
    if !incoming.core_definition_en.is_empty() && target.core_definition_en.is_empty() {
        target.core_definition_en = incoming.core_definition_en;
    }
    for alias in incoming.question_aliases {
        if !target.question_aliases.iter().any(|x| x.eq_ignore_ascii_case(&alias)) {
            target.question_aliases.push(alias);
        }
    }
    for src in incoming.sources {
        if !target.sources.iter().any(|s| s.path == src.path && s.line_start == src.line_start) {
            target.sources.push(src);
        }
    }
}

/// Extracts top-level keys under a YAML mapping section using indentation-aware scanning.
pub(super) fn extract_yaml_section_keys(yaml: &str, section_name: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let header = format!("{section_name}:");
    let mut in_section = false;
    let mut child_indent: Option<usize> = None;

    for line in yaml.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if !in_section {
            if indent == 0 && trimmed == header {
                in_section = true;
            }
            continue;
        }
        if indent == 0 {
            break;
        }
        if child_indent.is_none() {
            child_indent = Some(indent);
        }
        if Some(indent) == child_indent {
            if let Some(colon_idx) = trimmed.find(':') {
                let key = trimmed[..colon_idx].trim().trim_matches('"').trim_matches('\'');
                if !key.is_empty() && !key.starts_with('-') {
                    keys.push(key.to_string());
                }
            }
        }
    }
    keys
}

pub(super) fn extract_yaml_scalar(yaml: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    for line in yaml.lines() {
        if line.starts_with(' ') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix(&prefix) {
            let val = rest.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

pub(super) fn extract_markdown_section(md: &str, heading_needle: &str) -> Option<(usize, usize, String)> {
    let lines: Vec<&str> = md.lines().collect();
    let mut start_idx: Option<usize> = None;
    let mut start_level: usize = 0;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|&c| c == '#').count();
            let title = trimmed[level..].trim();
            if let Some(s_idx) = start_idx {
                if level <= start_level {
                    let body = lines[s_idx + 1..idx].join("\n");
                    return Some((s_idx + 1, idx, body));
                }
            } else if title.eq_ignore_ascii_case(heading_needle)
                || title
                    .to_ascii_lowercase()
                    .contains(&heading_needle.to_ascii_lowercase())
            {
                start_idx = Some(idx);
                start_level = level;
            }
        }
    }
    if let Some(s) = start_idx {
        let body = lines[s + 1..].join("\n");
        return Some((s + 1, lines.len(), body));
    }
    None
}

pub(super) fn distill_iql_atom(workspace_root: &Path) -> Option<ProductKnowledgeAtom> {
    let yaml_rel = "rule-catalog/vocabulary/inventory-query-language.yaml";
    let guide_rel = "rule-catalog/RULE_AUTHORING_GUIDE.md";
    let deck_rel = "docs/user-guide/deck/_deck_story.md";

    let yaml_text = read_bounded_utf8(&workspace_root.join(yaml_rel));
    let guide_text = read_bounded_utf8(&workspace_root.join(guide_rel));
    let deck_text = read_bounded_utf8(&workspace_root.join(deck_rel));

    if yaml_text.is_none() && guide_text.is_none() && deck_text.is_none() {
        return None;
    }

    let mut sources = Vec::new();
    let mut grammar_facts_ko = Vec::new();
    let mut grammar_facts_en = Vec::new();
    let mut boundaries_ko = vec![
        "읽기 전용(Read-Only) 경계: IQL은 서버가 검증한 스냅샷/인벤토리 읽기 질의만 수행하며 쓰기·변경·실행 권한(`execution_authority=false`)을 절대 부여하지 않습니다.".to_string(),
        "범위 강제: 카탈로그 용어가 서버 소유 구독/범위 정책을 넓히거나 프로바이더 검증을 우회할 수 없습니다.".to_string(),
        "브라우저 명령 파생 금지: Console UI는 IQL 표현식이나 출처 이름에서 Azure CLI/실행 명령을 임의로 파생하지 않으며, IQL과 `provider_execution` 증적을 분리 표시합니다.".to_string(),
    ];
    let mut boundaries_en = vec![
        "Read-only boundary: IQL compiles only server-verified inventory read queries and never grants mutation or execution authority (execution_authority=false).".to_string(),
        "Scope enforcement: Catalog terms cannot widen server-owned scope policy or bypass verification.".to_string(),
    ];

    if let Some(ref y) = yaml_text {
        let version = extract_yaml_scalar(y, "version").unwrap_or_else(|| "unknown".to_string());
        let schema_v = extract_yaml_scalar(y, "schema_version").unwrap_or_else(|| "1.0.0".to_string());
        let default_scope = extract_yaml_scalar(y, "default_scope").unwrap_or_else(|| "subscription".to_string());
        let signals = extract_yaml_section_keys(y, "signals");
        let query_kinds = extract_yaml_section_keys(y, "query_kinds");
        let scopes = extract_yaml_section_keys(y, "scopes");
        let states = extract_yaml_section_keys(y, "states");
        let has_suppresses = y.contains("suppresses:");

        grammar_facts_ko.push(format!(
            "카탈로그 버전: `{version}` (스키마 `{schema_v}`, 기본 조회 범위 `{default_scope}`)"
        ));
        if !query_kinds.is_empty() {
            let preview = query_kinds.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
            grammar_facts_ko.push(format!(
                "지원 질의 종류(`query_kinds`, 총 {}종): `{}`",
                query_kinds.len(),
                preview
            ));
            grammar_facts_en.push(format!(
                "Supported query_kinds ({}): {}",
                query_kinds.len(),
                preview
            ));
        }
        if !signals.is_empty() {
            grammar_facts_ko.push(format!(
                "의미 시그널(`signals`): 총 {}개 한/영 시그널 그룹(리소스, 위치, 상태, 진단, 활동, 플랫폼 장애 등)",
                signals.len()
            ));
            grammar_facts_en.push(format!("Semantic signal groups: {}", signals.len()));
        }
        if !scopes.is_empty() {
            let preview = scopes.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
            grammar_facts_ko.push(format!(
                "범위(`scopes`, {}종): `{}`",
                scopes.len(),
                preview
            ));
        }
        if !states.is_empty() {
            let preview = states.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
            grammar_facts_ko.push(format!(
                "상태(`states`, {}종): `{}`{}",
                states.len(),
                preview,
                if has_suppresses { " · 상충 표현 억제(`suppresses`) 규칙 지원" } else { "" }
            ));
        }

        sources.push(KnowledgeSourceRef {
            source_kind: "catalog".to_string(),
            authority_role: "configuration".to_string(),
            path: yaml_rel.to_string(),
            symbol: format!("inventory-query-language@{version}"),
            line_start: 1,
            line_end: y.lines().count().max(1),
            content_hash: content_hash_hex(y),
        });
    }

    let mut extra_guide_note = String::new();
    if let Some(ref g) = guide_text {
        if let Some((ls, le, sec_body)) = extract_markdown_section(g, "Inventory query language") {
            let first_para = first_meaningful_paragraph(&sec_body);
            if !first_para.is_empty() {
                extra_guide_note = first_para;
            }
            if sec_body.contains("1-16") {
                boundaries_ko.push(
                    "검증기 상한: 각 상태/연산 값 목록은 1~16개의 고유한 정규 값으로 제한되어 타입 지정 IQL 조건식이 검증기 경계 안에 유지됩니다.".to_string(),
                );
                boundaries_en.push(
                    "Verifier bound: Each state or operation value list is bounded to 1-16 unique canonical values.".to_string(),
                );
            }
            sources.push(KnowledgeSourceRef {
                source_kind: "doc".to_string(),
                authority_role: "design".to_string(),
                path: guide_rel.to_string(),
                symbol: "Inventory query language".to_string(),
                line_start: ls,
                line_end: le,
                content_hash: content_hash_hex(&sec_body),
            });
        }
    }

    if let Some(ref d) = deck_text {
        if let Some((idx, line)) = d
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains("Inventory Query Language"))
        {
            sources.push(KnowledgeSourceRef {
                source_kind: "doc".to_string(),
                authority_role: "design".to_string(),
                path: deck_rel.to_string(),
                symbol: "Inventory Query Language(IQL)".to_string(),
                line_start: idx + 1,
                line_end: idx + 1,
                content_hash: content_hash_hex(line),
            });
        }
    }

    let core_def_ko = if extra_guide_note.is_empty() {
        "FDAI에서 **IQL(Inventory Query Language)**은 자연어 운영 질문을 서버가 검증하는 타입 지정(typed) 인벤토리 읽기 질의로 정해진 규칙대로 컴파일하기 위한 **Catalog-as-Code 기반 인벤토리 질의 언어**입니다. OPA/Rego가 정책 평가를 담당하는 반면, IQL은 온톨로지 스냅샷 위에서 리소스·상태·범위·커버리지·관계를 안전하게 조회하는 읽기 전용 계약을 담당합니다.".to_string()
    } else {
        format!(
            "FDAI에서 **IQL(Inventory Query Language)**은 자연어 운영 질문을 서버가 검증하는 타입 지정(typed) 인벤토리 읽기 질의로 정해진 규칙대로 컴파일하기 위한 **Catalog-as-Code 기반 인벤토리 질의 언어**입니다. OPA/Rego가 정책 평가를 담당하는 반면, IQL은 온톨로지 스냅샷 위에서 리소스·상태·범위·커버리지·관계를 안전하게 조회합니다. (설계 문서 반영 요약: {})",
            truncate_chars(&extra_guide_note, 240)
        )
    };

    Some(ProductKnowledgeAtom {
        atom_id: "concept.iql".to_string(),
        kind: "DslSpec".to_string(),
        canonical_name_en: "Inventory Query Language (IQL)".to_string(),
        canonical_name_ko: "인벤토리 질의 언어 (IQL · Inventory Query Language)".to_string(),
        acronyms: vec!["IQL".to_string()],
        question_aliases: vec![
            "IQL이 뭐야?".to_string(),
            "iql 이 뭐야?".to_string(),
            "IQL이란?".to_string(),
            "IQL 설명해줘".to_string(),
            "Inventory Query Language가 뭐야?".to_string(),
            "What is IQL?".to_string(),
            "What is Inventory Query Language?".to_string(),
            "Explain IQL in FDAI".to_string(),
        ],
        disambiguation_not: vec![
            "Atlassian Jira JQL / Issue Query Language".to_string(),
            "Intermediate Query Language".to_string(),
            "Implicit Q-Learning (강화학습 알고리즘)".to_string(),
        ],
        one_line_summary_ko: "FDAI의 자연어 인벤토리 질문을 서버 검증 타입 지정(typed) 읽기 질의로 컴파일하는 Catalog-as-Code 기반 인벤토리 질의 언어입니다.".to_string(),
        one_line_summary_en: "FDAI's catalog-as-code inventory query language that compiles natural-language inventory questions into server-verified typed read queries.".to_string(),
        core_definition_ko: core_def_ko,
        core_definition_en: "In FDAI, Inventory Query Language (IQL) is the catalog-as-code query language defined in rule-catalog/vocabulary/inventory-query-language.yaml that compiles natural-language inventory prompts into server-verified, read-only typed inventory queries over observed snapshots.".to_string(),
        logic_steps_ko: vec![
            "1. 카탈로그 동결(Freeze): 런타임 시작 시 JSON Schema로 `inventory-query-language.yaml`의 필드와 상한을 검증한 뒤 불변 레지스트리로 동결합니다.".to_string(),
            "2. 의미 신호 및 의도 컴파일: 한/영 조사 정규화 후 시그널·질의 종류(`query_kinds`)·범위(`scopes`)·상태(`states`)·상충 억제(`suppresses`)를 매칭해 타입 지정 읽기 질의를 생성합니다.".to_string(),
            "3. 스냅샷 실행 및 증적 분리: Command Deck 턴 조회를 `IQL` 활동으로 실행·표시하며, Azure CLI/ARG 등 프로바이더 직접 실행 증적(`provider_execution`)과 엄격히 분리해 기록합니다.".to_string(),
        ],
        logic_steps_en: vec![
            "1. Schema validation and freeze: The runtime validates inventory-query-language.yaml against its JSON schema and freezes the registry before compiling prompts.".to_string(),
            "2. Deterministic typed compilation: Bilingual signals, query_kinds, scopes, states, and suppressions compile natural language into a bounded typed read query.".to_string(),
            "3. Snapshot read with separated evidence: Command Deck applies IQL to verified snapshots and keeps IQL separate from provider_execution records.".to_string(),
        ],
        grammar_facts_ko,
        grammar_facts_en,
        boundaries_ko,
        boundaries_en,
        status: "implemented".to_string(),
        owner: "Muninn · Bragi · SemanticQueryCompiler".to_string(),
        related_atoms: vec![
            "sys.operating-ontology".to_string(),
            "sys.semantic-routing".to_string(),
            "sys.bragi-conversation-boundary".to_string(),
            "sys.behavior-knowledge".to_string(),
        ],
        sources,
        execution_authority: false,
        is_tenant_observation: false,
    })
}

pub(super) fn distill_system_knowledge_catalog(workspace_root: &Path) -> Vec<ProductKnowledgeAtom> {
    let rel = "services_rs/system-knowledge-service/assets/fdai_system_knowledge_service/data/catalog.json";
    let Some(raw) = read_bounded_utf8(&workspace_root.join(rel)) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(records) = parsed.get("records").and_then(Value::as_array) else {
        return Vec::new();
    };
    let catalog_hash = content_hash_hex(&raw);
    let mut out = Vec::new();

    for rec in records {
        let kid = rec.get("knowledge_id").and_then(Value::as_str).unwrap_or("").trim();
        if kid.is_empty() {
            continue;
        }
        let title = rec.get("title").and_then(Value::as_str).unwrap_or(kid).trim();
        let owner = rec.get("owner").and_then(Value::as_str).unwrap_or("FDAI").trim();
        let status = rec.get("status").and_then(Value::as_str).unwrap_or("implemented").trim();

        let aliases: Vec<String> = rec
            .get("question_aliases")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        let designed: Vec<String> = rec
            .get("designed_behavior")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();

        let implemented: Vec<String> = rec
            .get("implemented_behavior")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();

        let limitations: Vec<String> = rec
            .get("limitations")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();

        let mut sources = Vec::new();
        if let Some(src_arr) = rec.get("sources").and_then(Value::as_array) {
            for s in src_arr {
                let spath = s.get("path").and_then(Value::as_str).unwrap_or("").trim();
                if spath.is_empty() || spath.contains("..") || spath.starts_with('/') {
                    continue;
                }
                sources.push(KnowledgeSourceRef {
                    source_kind: s.get("source_kind").and_then(Value::as_str).unwrap_or("doc").to_string(),
                    authority_role: s.get("authority_role").and_then(Value::as_str).unwrap_or("design").to_string(),
                    path: spath.to_string(),
                    symbol: s.get("symbol").and_then(Value::as_str).unwrap_or(title).to_string(),
                    line_start: usize::try_from(s.get("line_start").and_then(Value::as_u64).unwrap_or(1)).unwrap_or(1),
                    line_end: usize::try_from(s.get("line_end").and_then(Value::as_u64).unwrap_or(1)).unwrap_or(1),
                    content_hash: s
                        .get("blob_sha")
                        .and_then(Value::as_str)
                        .filter(|v| !v.is_empty())
                        .map_or_else(|| catalog_hash.clone(), |sha| format!("git-blob:{sha}")),
                });
            }
        }
        sources.push(KnowledgeSourceRef {
            source_kind: "catalog".to_string(),
            authority_role: "configuration".to_string(),
            path: rel.to_string(),
            symbol: kid.to_string(),
            line_start: 1,
            line_end: 1,
            content_hash: catalog_hash.clone(),
        });

        let summary_en = designed
            .first()
            .cloned()
            .unwrap_or_else(|| format!("{title} ({kid})"));
        let mut logic_steps_ko = Vec::new();
        let mut logic_steps_en = Vec::new();
        for d in &designed {
            logic_steps_ko.push(format!("[설계 계약] {d}"));
            logic_steps_en.push(format!("[Design Contract] {d}"));
        }
        for i in &implemented {
            logic_steps_ko.push(format!("[현행 구현] {i}"));
            logic_steps_en.push(format!("[Current Implementation] {i}"));
        }

        let mut acronyms = extract_acronyms_from_text(title);
        if kid == "iam-rbac-and-jwt-boundary" {
            acronyms.extend(["IAM".to_string(), "RBAC".to_string(), "JWT".to_string()]);
        } else if kid == "root-cause-analysis" {
            acronyms.push("RCA".to_string());
        } else if kid == "msrc-csaf-and-ai-security" {
            acronyms.extend(["MSRC".to_string(), "CSAF".to_string()]);
        }
        acronyms.sort();
        acronyms.dedup();

        let ko_title = korean_title_for_system_record(kid, title);
        let core_ko = format!(
            "**{ko_title}** (`{kid}`) · 소유: `{owner}`. {}",
            designed.join(" ")
        );

        out.push(ProductKnowledgeAtom {
            atom_id: format!("sys.{kid}"),
            kind: "ArchitectureComponent".to_string(),
            canonical_name_en: title.to_string(),
            canonical_name_ko: ko_title,
            acronyms,
            question_aliases: aliases,
            disambiguation_not: Vec::new(),
            one_line_summary_ko: format!("{title}: {}", truncate_chars(&summary_en, 180)),
            one_line_summary_en: summary_en.clone(),
            core_definition_ko: core_ko,
            core_definition_en: designed.join(" "),
            logic_steps_ko,
            logic_steps_en,
            grammar_facts_ko: Vec::new(),
            grammar_facts_en: Vec::new(),
            boundaries_ko: limitations.clone(),
            boundaries_en: limitations,
            status: status.to_string(),
            owner: owner.to_string(),
            related_atoms: Vec::new(),
            sources,
            execution_authority: false,
            is_tenant_observation: false,
        });
    }
    out
}

pub(super) fn korean_title_for_system_record(kid: &str, fallback: &str) -> String {
    match kid {
        "action-safety" => "액션 안전성 및 권한 경계 (Action Safety)".to_string(),
        "audit-chain-and-tamper-evidence" => "Saga 해시 체인 감사 원장 및 DSSE 서명 검증".to_string(),
        "behavior-knowledge" => "행동 지식 인덱스 (Behavior Knowledge)".to_string(),
        "bragi-conversation-boundary" => "Bragi 대화 표현 경계 (Conversation Boundary)".to_string(),
        "operating-ontology" => "FDAI 운영 온톨로지 (Operating Ontology)".to_string(),
        "pantheon" => "FDAI 에이전트 15종 (Agent Pantheon)".to_string(),
        "root-cause-analysis" => "근본 원인 분석 (RCA · Root Cause Analysis)".to_string(),
        "rules-and-framework-governance" => "운영 규칙 및 프레임워크 거버넌스 (MCSB/WARA/OPA)".to_string(),
        "semantic-routing" => "의미 기반 라우팅 및 T0/T1/T2 계층 (Semantic Routing)".to_string(),
        "seven-safeguard-execution-boundary" => "7대 안전장치 실행 경계 (Seven Safeguards)".to_string(),
        "system-knowledge-service" => "시스템 지식 서비스 (System Knowledge Service)".to_string(),
        _ => fallback.to_string(),
    }
}

pub(super) fn distill_behavior_seeds(workspace_root: &Path) -> Vec<ProductKnowledgeAtom> {
    let rel = "services_rs/core-control-plane/assets/fdai/delivery/behavior_knowledge/behavior_seeds.generated.json";
    let Some(raw) = read_bounded_utf8(&workspace_root.join(rel)) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(seeds) = parsed.get("seeds").and_then(Value::as_array) else {
        return Vec::new();
    };
    let seed_hash = content_hash_hex(&raw);
    let mut out = Vec::new();

    for seed in seeds {
        let bid = seed.get("behavior_id").and_then(Value::as_str).unwrap_or("").trim();
        if bid.is_empty() {
            continue;
        }
        let owner = seed.get("owner").and_then(Value::as_str).unwrap_or("FDAI").trim();
        let status = seed.get("status").and_then(Value::as_str).unwrap_or("implemented").trim();
        let subject_id = seed.get("subject_id").and_then(Value::as_str).unwrap_or(bid).trim();

        let aliases: Vec<String> = seed
            .get("question_aliases")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();

        let ko = seed.get("ko");
        let en = seed.get("english");

        let collect_arr = |obj: Option<&Value>, key: &str| -> Vec<String> {
            obj.and_then(|v| v.get(key))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default()
        };

        let ko_trigger = collect_arr(ko, "trigger");
        let ko_steps = collect_arr(ko, "steps");
        let ko_outcomes = collect_arr(ko, "outcomes");
        let ko_safety = collect_arr(ko, "safety");
        let ko_exclusions = collect_arr(ko, "exclusions");

        let en_trigger = collect_arr(en, "trigger");
        let en_steps = collect_arr(en, "steps");
        let en_outcomes = collect_arr(en, "outcomes");
        let en_safety = collect_arr(en, "safety");
        let en_exclusions = collect_arr(en, "exclusions");

        let mut logic_ko = Vec::new();
        for t in &ko_trigger {
            logic_ko.push(format!("[트리거] {t}"));
        }
        for s in &ko_steps {
            logic_ko.push(format!("[처리 단계] {s}"));
        }
        for o in &ko_outcomes {
            logic_ko.push(format!("[결과] {o}"));
        }

        let mut logic_en = Vec::new();
        for t in &en_trigger {
            logic_en.push(format!("[Trigger] {t}"));
        }
        for s in &en_steps {
            logic_en.push(format!("[Steps] {s}"));
        }
        for o in &en_outcomes {
            logic_en.push(format!("[Outcomes] {o}"));
        }

        let mut bounds_ko = ko_safety;
        bounds_ko.extend(ko_exclusions);
        let mut bounds_en = en_safety;
        bounds_en.extend(en_exclusions);

        let mut sources = vec![KnowledgeSourceRef {
            source_kind: "seed".to_string(),
            authority_role: "configuration".to_string(),
            path: rel.to_string(),
            symbol: bid.to_string(),
            line_start: 1,
            line_end: 1,
            content_hash: seed_hash.clone(),
        }];
        if let Some(src_arr) = seed.get("sources").and_then(Value::as_array) {
            for s in src_arr.iter().take(3) {
                let spath = s.get("path").and_then(Value::as_str).unwrap_or("").trim();
                if spath.is_empty() || spath.contains("..") || spath.starts_with('/') {
                    continue;
                }
                sources.push(KnowledgeSourceRef {
                    source_kind: s.get("source_kind").and_then(Value::as_str).unwrap_or("code").to_string(),
                    authority_role: s.get("authority_role").and_then(Value::as_str).unwrap_or("implementation").to_string(),
                    path: spath.to_string(),
                    symbol: s.get("symbol").and_then(Value::as_str).unwrap_or(subject_id).to_string(),
                    line_start: usize::try_from(s.get("line_start").and_then(Value::as_u64).unwrap_or(1)).unwrap_or(1),
                    line_end: usize::try_from(s.get("line_end").and_then(Value::as_u64).unwrap_or(1)).unwrap_or(1),
                    content_hash: s
                        .get("blob_sha")
                        .and_then(Value::as_str)
                        .map_or_else(|| seed_hash.clone(), |sha| format!("git-blob:{sha}")),
                });
            }
        }

        let summary_ko = ko_steps
            .first()
            .or_else(|| ko_outcomes.first())
            .cloned()
            .unwrap_or_else(|| format!("{subject_id} 행동 계약"));
        let summary_en = en_steps
            .first()
            .or_else(|| en_outcomes.first())
            .cloned()
            .unwrap_or_else(|| format!("{subject_id} behavior contract"));

        out.push(ProductKnowledgeAtom {
            atom_id: format!("behavior.{bid}"),
            kind: "BehaviorContract".to_string(),
            canonical_name_en: format!("{subject_id} ({bid})"),
            canonical_name_ko: format!("{subject_id} 행동 계약 (`{bid}`)"),
            acronyms: extract_acronyms_from_text(subject_id),
            question_aliases: aliases,
            disambiguation_not: Vec::new(),
            one_line_summary_ko: summary_ko.clone(),
            one_line_summary_en: summary_en.clone(),
            core_definition_ko: format!("{summary_ko} (소유: `{owner}`)"),
            core_definition_en: format!("{summary_en} (owner: {owner})"),
            logic_steps_ko: logic_ko,
            logic_steps_en: logic_en,
            grammar_facts_ko: Vec::new(),
            grammar_facts_en: Vec::new(),
            boundaries_ko: bounds_ko,
            boundaries_en: bounds_en,
            status: status.to_string(),
            owner: owner.to_string(),
            related_atoms: vec!["sys.behavior-knowledge".to_string()],
            sources,
            execution_authority: false,
            is_tenant_observation: false,
        });
    }
    out
}
