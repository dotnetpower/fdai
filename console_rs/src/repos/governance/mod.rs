//! Domain 4 (`governance`, 13 panels) PostgreSQL repository, including Foundry+ Data Lineage.
//!
//! Queries live local/managed PostgreSQL projections and tables directly with bounded
//! read-only queries (`DbHandle::query_single_readonly`) and audited KV mutations
//! (`DbHandle::execute_audited_kv_mutation`). Never fabricates `0` when unreachable.


use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use crate::governance_security_policy::{
    format_kst_ymd_date, kev_alert_watermark_triggered, promotion_gate_margin_passed,
    security_coverage_ratio, wilson_assurance_lb95, SecurityGovernanceAssurance,
};
use crate::lineage_graph_layout::{
    lineage_coverage_wilson_lb95, lineage_stage_ratio, LineageGraphMetrics,
};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

mod rules_cache;
pub use rules_cache::{is_mandatory_rule_severity, ontology_type_label_ko, ontology_type_community, is_uuid_like, resource_type_label_ko, resolve_ontology_display_name, fetch_rule_severity, fetch_ontology_summary, fetch_ontology_graph};
#[allow(unused_imports)]
use rules_cache::{RULE_LIST_KV_KEY, MAX_RULE_LIST_JSON_BYTES, MAX_RULE_FILTER_QUERY_LEN, RawRuleBrief, RawExplanationDetails, RawExplanation, RawAppliesTo, RawRemediation, RawCheckLogic, RawProvenance, RawRuleDetail, RawRuleListDoc, CachedRuleDetail, RuleCatalogSnapshot, RULE_CATALOG_SNAPSHOT_CACHE, RULE_CATALOG_REFRESH_LOCK, CachedFrameworkControl, CachedFrameworkControls, FRAMEWORK_CONTROLS_CACHE, parse_framework_controls_json, load_framework_controls_cached, rule_detail_sort_rank, parse_rule_catalog_snapshot, load_rule_catalog_snapshot, clean_opt, clean_opt_bounded, extract_sub_and_rg, load_rule_overrides};
mod temporal_causal_hot_summary;
mod ontology_graph;
pub use ontology_graph::{fetch_ontology_instances_states, fetch_ontology_instances, fetch_ontology_instances_explore, fetch_lineage};
pub(crate) use ontology_graph::{collection_label_ko, humanize_rule_title_ko};
#[allow(unused_imports)]
use ontology_graph::{extract_key_ontology_properties, extract_recorded_state_3axis, resolve_applicable_actions_for_resource_type, humanize_doc_resource_ko, rule_title_needs_korean_enrichment, DbRuleMeta};
mod catalog_documents;
pub use catalog_documents::{invalidate_rule_enrichment_cache, enrich_upstream_rules_payload, fetch_subscription_shield_rules_fast, fetch_catalog_documents, fetch_catalog_documents_filtered, fetch_rules, SubscriptionShieldOperationalRule};
pub(crate) use catalog_documents::{humanize_governance_doc_title_ko, humanize_trust_domain_ko};
#[allow(unused_imports)]
use catalog_documents::{RuleEnrichCacheEntry, RULE_ENRICH_CACHE_TTL_SECS, RULE_ENRICH_CACHE_MAX_ENTRIES, RULE_ENRICH_META_CACHE, rule_enrich_cache, BaselineRuleOutcome, ObservedOntologyResource, GovernanceOntologyIndex, ONTOLOGY_INDEX_CACHE_TTL_SECS, ONTOLOGY_INDEX_CACHE, load_governance_ontology_index, is_high_or_critical_severity, infer_observing_agent, resource_matches_type_hint, format_unix_secs_iso, build_observation_evidence_json, standard_framework_interview_choices, standard_cve_interview_choices, standard_unknown_vuln_interview_choices, extract_hints_from_rule_ids_and_text, format_rule_resource_type, utf8_truncate, RuleGuidanceInput, build_rule_guidance_ko, load_baseline_outcomes, SubscriptionShieldRulePack, EMBEDDED_SUB_SHIELD_RULES_JSON};
mod rules_evaluation;
pub use rules_evaluation::{load_subscription_security_operational_rules, find_subscription_shield_rule, is_subscription_shield_locked_rule, SubscriptionShieldLiveRuleOutcome, parse_operator_shield_outcomes, load_subscription_shield_live_outcomes, fetch_rules_filtered, fetch_rules_filtered_view, fetch_rules_filtered_view_with_outcomes, fetch_rule_detail, fetch_rule_detail_with_outcomes, request_rule_agent_verification, fetch_rules_findings_summary, update_rule_activation, fetch_mandatory_rule_counts, enforce_mandatory_rules};
#[allow(unused_imports)]
use rules_evaluation::{SUB_SHIELD_RULES_CACHE, matches_sub_shield_filters, render_subscription_shield_rule_json, RULE_VERIFY_REQUESTS_KV_KEY, MAX_RULE_VERIFY_REQUESTS, RULE_VERIFY_WRITE_LOCK, MAX_EXEMPTION_TTL_MS};
mod blast_radius;
pub use blast_radius::fetch_blast_radius;
mod exemptions_and_gates_p1;
pub use exemptions_and_gates_p1::{GovernanceExemptionCreateReq, validate_governance_exemption_request, create_governance_exemption, revoke_governance_exemption, list_governance_exemptions, CandidateRuleCreateReq, CandidateRulePromoteReq, register_candidate_rule, list_candidate_rules, promote_candidate_rule, fetch_trust_routing, fetch_scope, fetch_architecture};
#[allow(unused_imports)]
use exemptions_and_gates_p1::{MIN_CANDIDATE_BACKTEST_SAMPLES, MAX_GOVERNANCE_TEXT_BYTES, MAX_STRUCTURAL_PATTERN_BYTES, has_forbidden_control_chars, is_wildcard_exemption_scope, is_strict_candidate_id, is_valid_var_approval_id, is_safe_governance_token, extract_real_cidr, classify_arch_edge_category};
mod exemptions_and_gates_p2;
pub use exemptions_and_gates_p2::{fetch_promotion_gates, load_workflow_drafts_map, validate_workflow_draft_static};
#[allow(unused_imports)]
use exemptions_and_gates_p2::{WORKFLOW_DRAFTS_KV_KEY, MAX_WORKFLOW_DRAFTS, MAX_WORKFLOW_STEPS, WORKFLOW_DRAFTS_WRITE_LOCK, is_valid_workflow_slug, is_valid_workflow_version, is_valid_workflow_step_kind, is_safe_workflow_ref, sanitize_workflow_trigger, sanitize_workflow_promotion_gate};
mod workflow_drafts;
pub use workflow_drafts::{save_workflow_draft, delete_workflow_draft, fetch_workflows, fetch_knowledge};
#[allow(unused_imports)]
use workflow_drafts::{framework_domain_label_ko, EMBEDDED_CSA_CASA_JSON, EMBEDDED_CSA_ALZ_REVIEW_JSON, EMBEDDED_CSA_GOLIVE_JSON, EMBEDDED_CSA_MISSION_CRITICAL_JSON, EMBEDDED_CSA_WAF_MATURITY_JSON, EMBEDDED_CSA_FINOPS_JSON};
mod assessment_interviews;
pub use assessment_interviews::{is_csa_assessment_key, csa_assessment_counts, load_assessment_interviews, is_unified_interview_scope_key, save_assessment_interview, fetch_csa_assessment, fetch_frameworks, MsrcProductRef, MsrcCveEntry, MsrcCsafCatalogCache, UnknownVulnLensEntry, AnalysisComponentEntry, SecurityPolicyDocSummary};
#[allow(unused_imports)]
use assessment_interviews::{EMBEDDED_CSA_DEVOPS_JSON, ASSESSMENT_INTERVIEWS_KV_KEY, CSA_ASSESSMENT_CATALOGS, csa_assessment_catalogs, ASSESSMENT_INTERVIEWS_WRITE_LOCK, assessment_interviews_write_lock, is_valid_assessment_control_id, catalog_contains_control_id, MAX_ASSESSMENT_INTERVIEWS, sanitize_optional_evidence_ref, format_utc_now_iso, active_rule_guidance_ko};
mod security_csaf_catalog_p1;
pub use security_csaf_catalog_p1::{CodeSecurityCatalogCache, load_msrc_csaf_catalog_cached, load_code_security_governance_cached, fetch_security_cves};
#[allow(unused_imports)]
use security_csaf_catalog_p1::{FilteredCvePage, MAX_CATALOG_FILE_BYTES, MAX_MSRC_SHARDS, MAX_RUNTIME_CVE_ROWS, MSRC_CSAF_CACHE, CODE_SECURITY_CACHE, read_catalog_file_bounded, encode_query_component, sanitize_https_url, now_unix_secs, load_msrc_csaf_catalog_async, load_code_security_governance_async, resolve_rule_catalog_root, classify_cve_priority_and_sla, severity_sort_rank, exploit_sort_rank, build_msrc_csaf_catalog, lens_title_ko, parse_inline_yaml_list, strip_yaml_quotes, parse_lenses_yaml, parse_analysis_components_yaml, summarize_policy_yaml, build_code_security_governance_cache, fetch_msrc_projection_and_runtime_cves, humanize_msrc_title_ko, weakness_class_label_ko, humanize_runtime_cve_title_ko, cve_entry_to_json, is_urgent_msrc_advisory, query_msrc_cves_from_cache};
mod live_cve_feed;
pub use live_cve_feed::{EffectiveCveCatalog, LiveCveFeedMeta, LiveCveSyncRunRecord, load_effective_cve_catalog_async, load_live_cve_sync_history, spawn_live_cve_feed_sync_worker, trigger_live_cve_feed_sync};
mod security_csaf_catalog_p2;
pub use security_csaf_catalog_p2::{fetch_security_unknown_vulns};
mod security_vulns;
pub use security_vulns::{fetch_security_governance_posture, fetch_lineage_graph};
#[allow(unused_imports)]
use security_vulns::{intern_dict, lineage_source_label_ko, lineage_audit_action_label_ko, lineage_audit_concept_group, classify_lineage_resource_type_and_domain, OPERATIONAL_DOCS_KV_KEY, MAX_OPERATIONAL_DOCS, MAX_VERSIONS_PER_DOC, MAX_UPLOAD_RAW_BYTES};
mod document_upload_parser;
pub use document_upload_parser::{distill_document_to_causal_ontology};
#[allow(unused_imports)]
use document_upload_parser::{MAX_UNZIP_TOTAL_BYTES, MAX_ZIP_ENTRIES, OPERATIONAL_DOCS_WRITE_LOCK, operational_docs_write_lock, sha256_hex_bytes, decode_base64_bounded, BitReader, HuffTable, inflate_raw_bounded, MAX_ZIP_EXPANSION_RATIO, is_safe_zip_entry_path, read_zip_entries_bounded, xml_unescape_basic, extract_xml_tag_texts, extract_ooxml_slide_number, extract_pptx_content, extract_docx_content, extract_pdf_literal_strings, MAX_PDF_STREAMS, is_pdf_stream_boundary, extract_pdf_content, mask_sensitive_text_ci_marker, mask_sensitive_text, scan_upload_security, normalize_document_stem, markdown_to_blocks, blocks_to_markdown, build_document_chunks, tokenize_for_similarity, jaccard_similarity, compute_line_diff_summary, canonicalize_concept_id, classify_distilled_entity_kind, MAX_DISTILLED_ENTITIES, MAX_DISTILLED_EDGES};
mod document_ontology_projector;
pub use document_ontology_projector::{build_document_projection_sql_batch, build_document_purge_sql_batch, compute_deterministic_384_embedding, delete_operational_document, extract_prose_and_table_causal_links, invalidate_all_document_caches, reconcile_all_operational_documents_projections, spawn_document_projection_reconciler, sync_document_projection_atomic};
mod document_causal_distiller;
pub use document_causal_distiller::{fetch_operational_documents_unified, save_operational_document, toggle_operational_document_active, revert_operational_document, distill_operational_document_now, analyze_document_upload, commit_document_upload, infer_document_causal_ontology, fetch_live_subscription_shield_projection, fetch_governance_interview_queue};
#[allow(unused_imports)]
use document_causal_distiller::{load_operational_documents_map, persist_operational_documents_map, MAX_DOC_MARKDOWN_BYTES, MAX_DOC_BLOCK_TEXT_CHARS, sanitize_doc_collection, is_valid_user_doc_id, sanitize_doc_blocks, format_user_doc_for_console, is_valid_sha256_hex, sanitize_optional_ref_id, save_operational_document_with_upload_meta, MAX_CAUSAL_INFER_NODES, MAX_CAUSAL_INFER_EDGES, MAX_CAUSAL_DFS_VISITS, extract_subscription_scope_from_id, extract_resource_group_from_id, map_ontology_resource_to_security_node, map_ontology_link_to_security_relation, MAX_SHIELD_PROJECTION_SUBSCRIPTIONS, MAX_SHIELD_NODES_PER_SUB, MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS};

#[cfg(test)]
mod tests;
