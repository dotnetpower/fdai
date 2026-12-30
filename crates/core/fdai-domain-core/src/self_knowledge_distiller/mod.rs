// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! FDAI L0-Meta Self-Knowledge Distillation Compiler, Live Auto-Refresh Store, and Retriever.
//!
//! Distills FDAI's own product concepts, DSL contracts (such as Inventory Query Language / IQL),
//! behavior specifications, and design documents into a structured, read-only meta-ontology
//! (`execution_authority = false`, `is_tenant_observation = false`).
//!
//! When underlying design documents or rule-catalog files change on disk, [`LiveSelfKnowledgeStore`]
//! detects the deterministic source fingerprint delta and atomically recompiles the distilled
//! catalog without requiring a server restart.


use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

mod part1_knowledgegraphedge;
#[allow(unused_imports)]
pub use part1_knowledgegraphedge::{SELF_KNOWLEDGE_SCHEMA_VERSION, KnowledgeGraphEdge, sanitize_distilled_text, SelfKnowledgeIntent, KnowledgeSourceRef, ProductKnowledgeAtom, CompiledSelfKnowledgeCatalog, export_compiled_bundle_json, verify_bundle_matches_workspace, SelfKnowledgeHit, RefreshOutcome, LiveSelfKnowledgeStore, compute_workspace_knowledge_fingerprint, compile_workspace_self_knowledge};
#[allow(unused_imports)]
use part1_knowledgegraphedge::{MAX_SOURCE_FILE_BYTES, MAX_SCANNED_FILES, MIN_MATCH_SCORE, RECENT_MTIME_WINDOW_SECS, redact_secret_tokens, FileFingerprintCacheEntry, fnv1a_64, content_hash_hex, is_safe_relative_path, collect_watched_files, walk_allowed_dir, compute_workspace_knowledge_fingerprint_cached, read_bounded_utf8_confined, read_bounded_utf8, sanitize_atom_fields, merge_doc_updates, extract_yaml_section_keys, extract_yaml_scalar, extract_markdown_section, distill_iql_atom, distill_system_knowledge_catalog, korean_title_for_system_record, distill_behavior_seeds};
mod part2_distill_core_fdai_terms;
#[allow(unused_imports)]
pub use part2_distill_core_fdai_terms::{classify_self_knowledge_intent, query_self_knowledge, render_t0_concept_answer_ko, build_closed_evidence_pack, build_meta_citations_json};
#[allow(unused_imports)]
use part2_distill_core_fdai_terms::{distill_core_fdai_terms, list_yaml_stems, distill_ontology_catalog_summary, distill_pantheon_stewardship, load_implementation_ledger_statuses, distill_markdown_docs, MarkdownEssence, parse_markdown_essence, first_meaningful_paragraph, is_valid_acronym_token, extract_acronyms_from_text, truncate_chars, tokenize_normalized, idf_body_token_weight, is_english_prompt, human_status_ko, is_comparison_prompt};

#[cfg(test)]
mod tests;
