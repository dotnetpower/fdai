// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
use crate::repos::remediation_deadline;
use fdai_domain_core::code_security_rules::severity_of_cvss;
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use fdai_http_runtime::rule_switch::SwitchedBy;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

mod rules_cache;
#[allow(unused_imports)]
use rules_cache::{
    clean_opt, clean_opt_bounded, extract_sub_and_rg, invalidate_rule_overrides_cache,
    load_framework_controls_cached, load_rule_catalog_snapshot, load_rule_overrides,
    parse_framework_controls_json, parse_rule_catalog_snapshot, rule_detail_sort_rank,
    rule_has_evaluator, RuleActivation,
    CachedFrameworkControl, CachedFrameworkControls, CachedRuleDetail, RawAppliesTo, RawCheckLogic,
    RawExplanation, RawExplanationDetails, RawProvenance, RawRemediation, RawRuleBrief,
    RawRuleDetail, RawRuleListDoc, RuleCatalogSnapshot, FRAMEWORK_CONTROLS_CACHE,
    MAX_RULE_FILTER_QUERY_LEN, MAX_RULE_LIST_JSON_BYTES, RULE_CATALOG_REFRESH_LOCK,
    RULE_CATALOG_SNAPSHOT_CACHE, RULE_LIST_KV_KEY,
};
pub use rules_cache::{
    fetch_ontology_graph, fetch_ontology_summary, fetch_rule_severity, is_mandatory_rule_severity,
    is_uuid_like, ontology_type_community, ontology_resource_type_label_ko, ontology_type_label_ko,
    resolve_ontology_display_name,
    resource_type_label_ko, spawn_rule_catalog_warmup,
};
pub(crate) use rules_cache::resolve_rule_display_meta_map;
mod inventory_now;
pub(crate) mod lineage_flow;
pub(crate) mod lineage_records;
pub(crate) mod setting_history;
pub(crate) mod type_usage;
pub(crate) mod relation_map;
pub(crate) mod access_rights;
mod ontology_graph;
mod ontology_instances_states;
mod temporal_causal_hot_summary;
pub(crate) use ontology_graph::{collection_label_ko, humanize_rule_title_ko};
#[allow(unused_imports)]
use ontology_graph::{
    extract_key_ontology_properties, extract_recorded_state_3axis, humanize_doc_resource_ko,
    rule_title_needs_korean_enrichment, sql_ontology_resource_priority_case, DbRuleMeta,
};
pub use ontology_graph::{
    fetch_lineage, fetch_ontology_instances, fetch_ontology_instances_explore,
};
pub use ontology_instances_states::fetch_ontology_instances_states;
mod catalog_documents;
mod framework_live_evaluator;
mod rule_guidance_en;
use rule_guidance_en::{
    build_rule_guidance_en, insert_missing_guidance_en, rule_guidance_en, RuleGuidanceEnInput,
};
mod finding_facts;
mod ontology_type_index;
pub(crate) mod public_exposure;
mod system_map;
pub use system_map::{fetch_system_map, map_edits, save_map_groups};
mod shield_attack_steps;
mod shield_live_evaluator;
mod framework_property_check;
pub use finding_facts::{apply_observe_only_modes, observe_only_activation_filter};
#[allow(unused_imports)]
use catalog_documents::{
    build_observation_evidence_json, build_rule_guidance_ko, compute_hint_canon_mask,
    compute_resource_canon_mask, extract_hints_from_rule_ids_and_text, format_rule_resource_type,
    is_compute_vm_resource_type, resource_type_matches_token,
    format_unix_secs_iso, infer_observing_agent, is_high_or_critical_severity,
    load_baseline_outcomes, load_governance_ontology_index, rule_enrich_cache,
    standard_cve_interview_choices, standard_framework_interview_choices,
    standard_unknown_vuln_interview_choices, utf8_truncate, BaselineRuleOutcome,
    GovernanceOntologyIndex, ObservedOntologyResource, RuleEnrichCacheEntry, RuleGuidanceInput,
    SubscriptionShieldRulePack, EMBEDDED_SUB_SHIELD_RULES_JSON, ONTOLOGY_INDEX_CACHE,
    ONTOLOGY_INDEX_CACHE_TTL_SECS, RULE_ENRICH_CACHE_MAX_ENTRIES, RULE_ENRICH_CACHE_TTL_SECS,
    RULE_ENRICH_META_CACHE,
};
#[cfg(test)]
use catalog_documents::resource_matches_type_hint;
pub use catalog_documents::{
    enrich_upstream_rules_payload, fetch_catalog_documents, fetch_catalog_documents_filtered,
    fetch_rules, fetch_subscription_shield_rules_fast, invalidate_rule_enrichment_cache,
    SubscriptionShieldOperationalRule,
};
pub(crate) use catalog_documents::{humanize_governance_doc_title_ko, humanize_trust_domain_ko};
mod rules_evaluation;
pub use rules_evaluation::{
    fetch_mandatory_rule_counts, fetch_rule_detail,
    fetch_rule_detail_with_outcomes, fetch_rules_filtered, fetch_rules_filtered_view,
    fetch_rules_filtered_view_with_outcomes, fetch_rules_findings_summary,
    find_subscription_shield_rule,
    load_subscription_security_operational_rules, load_subscription_shield_live_outcomes,
    parse_operator_shield_outcomes, update_rule_activation,
    SubscriptionShieldLiveRuleOutcome,
};
#[allow(unused_imports)]
use rules_evaluation::{
    matches_sub_shield_filters, render_subscription_shield_rule_json, shield_rule_on,
    switched_off_shield_signatures, MAX_EXEMPTION_TTL_MS,
    SUB_SHIELD_RULES_CACHE,
};
mod rule_rechecks;
pub use rule_rechecks::{fetch_rule_recheck, request_rule_recheck};
mod rules_index;
pub use rules_index::{fetch_reference_rules, fetch_rules_index, forget_rule_results};
mod monitoring_settings;
pub use monitoring_settings::{fetch_monitoring_settings, save_monitoring_settings};
mod normal_work;
pub use normal_work::{fetch_normal_work, save_normal_work, NormalWorkRefusal};
mod rule_changes;
mod rule_standing;
pub use rule_changes::fetch_rule_changes;
mod exemptions_and_gates_p1;
mod scope_groups;
mod blast_radius;
#[allow(unused_imports)]
use exemptions_and_gates_p1::{
    classify_arch_edge_category, extract_real_cidr, has_forbidden_control_chars,
    is_safe_governance_token, is_strict_candidate_id,
    is_wildcard_exemption_scope, MAX_GOVERNANCE_TEXT_BYTES, MAX_STRUCTURAL_PATTERN_BYTES,
    MIN_CANDIDATE_BACKTEST_SAMPLES,
};
pub use exemptions_and_gates_p1::{
    create_governance_exemption, fetch_architecture, fetch_scope,
    list_candidate_rules, list_governance_exemptions, promote_candidate_rule,
    register_candidate_rule, revoke_governance_exemption, validate_governance_exemption_request,
    CandidateRuleCreateReq, CandidateRulePromoteReq, GovernanceExemptionCreateReq,
};
pub(crate) use exemptions_and_gates_p1::EXEMPTION_STATUS_SQL;
pub(crate) use blast_radius::impact_runs_to_holder;
pub use blast_radius::{fetch_blast_radius, fetch_blast_radius_list};
mod trust_routing;
pub use trust_routing::fetch_trust_routing;
mod exemptions_and_gates_p2;
pub use exemptions_and_gates_p2::{
    fetch_promotion_gates, load_workflow_drafts_map, validate_workflow_draft_static,
};
#[allow(unused_imports)]
use exemptions_and_gates_p2::{
    is_safe_workflow_ref, is_valid_workflow_slug, is_valid_workflow_step_kind,
    is_valid_workflow_version, sanitize_workflow_promotion_gate, sanitize_workflow_trigger,
    MAX_WORKFLOW_DRAFTS, MAX_WORKFLOW_STEPS, WORKFLOW_DRAFTS_KV_KEY, WORKFLOW_DRAFTS_WRITE_LOCK,
};
mod promotion_evidence;
pub use promotion_evidence::{
    gate_evidence_text, gate_state_text, gate_totals_text, report_promotion_gates,
};
mod workflow_drafts;
pub use workflow_drafts::{
    delete_workflow_draft, fetch_knowledge, fetch_workflows, save_workflow_draft,
};
#[allow(unused_imports)]
use workflow_drafts::{
    framework_domain_label_ko, EMBEDDED_CSA_ALZ_REVIEW_JSON, EMBEDDED_CSA_CASA_JSON,
    EMBEDDED_CSA_FINOPS_JSON, EMBEDDED_CSA_GOLIVE_JSON, EMBEDDED_CSA_MISSION_CRITICAL_JSON,
    EMBEDDED_CSA_WAF_MATURITY_JSON,
};
mod assessment_interviews;
#[allow(unused_imports)]
use assessment_interviews::{
    active_rule_guidance_ko, assessment_interviews_write_lock, catalog_contains_control_id,
    csa_assessment_catalogs, format_utc_now_iso, is_valid_assessment_control_id,
    sanitize_optional_evidence_ref, ASSESSMENT_INTERVIEWS_KV_KEY, ASSESSMENT_INTERVIEWS_WRITE_LOCK,
    CSA_ASSESSMENT_CATALOGS, EMBEDDED_CSA_DEVOPS_JSON, MAX_ASSESSMENT_INTERVIEWS,
};
use assessment_interviews::interview_satisfaction;
pub use assessment_interviews::{
    csa_assessment_counts, fetch_csa_assessment, fetch_frameworks, is_csa_assessment_key,
    is_unified_interview_scope_key, load_assessment_interviews, save_assessment_interview,
    warm_framework_summary_shared_caches, AnalysisComponentEntry, MsrcCsafCatalogCache,
    MsrcCveEntry, MsrcProductRef, SecurityPolicyDocSummary, UnknownVulnLensEntry,
};
mod cve_scope_precision;
#[allow(unused_imports)]
use cve_scope_precision::{
    contains_word_token, infer_canonical_azure_resource_types_expanded,
    infer_live_cve_canonical_resource_types, is_non_azure_endpoint_or_appliance_advisory,
};
mod msrc_assessment;
#[allow(unused_imports)]
use msrc_assessment::{
    build_extra_runtime_cve_entries, build_msrc_advisory_assessment,
    build_msrc_framework_controls_page, classify_msrc_advisory_state,
    collect_runtime_cve_rows_from_ops_security, infer_canonical_azure_resource_types,
    detected_cve_entries, runtime_detected_facets,
    MsrcAdvisoryAssessmentBundle, MsrcAdvisoryEvalState, MsrcFrameworkPageOutput,
};
mod security_csaf_catalog_p1;
#[allow(unused_imports)]
use security_csaf_catalog_p1::{
    build_code_security_governance_cache, build_msrc_csaf_catalog, cve_priority_tier,
    cve_entry_to_json, encode_query_component, exploit_sort_rank,
    fetch_msrc_projection_and_runtime_cves, fetch_msrc_projection_and_runtime_cves_with_ops_sec,
    humanize_msrc_title_ko, humanize_runtime_cve_title_ko, invalidate_msrc_runtime_cache,
    is_urgent_msrc_advisory, lens_title_ko, load_code_security_governance_async,
    load_msrc_csaf_catalog_async, normalize_msrc_remediation, now_unix_secs,
    parse_analysis_components_yaml,
    parse_inline_yaml_list, parse_lenses_yaml, query_msrc_cves_from_cache,
    read_catalog_file_bounded, resolve_rule_catalog_root, sanitize_https_url, severity_sort_rank,
    strip_yaml_quotes, summarize_policy_yaml, weakness_class_label_ko, FilteredCvePage,
    CODE_SECURITY_CACHE, MAX_CATALOG_FILE_BYTES, MAX_MSRC_SHARDS, MAX_RUNTIME_CVE_ROWS,
    MSRC_CSAF_CACHE,
};
pub use security_csaf_catalog_p1::{
    fetch_security_cves, invalidate_msrc_runtime_cache as invalidate_security_runtime_cache,
    load_code_security_governance_cached, load_msrc_csaf_catalog_cached, CodeSecurityCatalogCache,
};
mod cve_feed_sources;
pub use cve_feed_sources::public_lists;
mod packaged_lists;
pub use packaged_lists::use_packaged_lists;
mod live_cve_feed;
pub use live_cve_feed::{
    public_feed_schedule, BlockedSince, RenewalSchedule,
    load_effective_cve_catalog_async, load_live_cve_sync_history, spawn_live_cve_feed_sync_worker,
    trigger_live_cve_feed_sync, EffectiveCveCatalog, LiveCveFeedMeta, LiveCveSyncRunRecord,
};
mod nvidia_gpu_cve_feed;
#[allow(unused_imports)]
use nvidia_gpu_cve_feed::{
    apply_nvidia_gpu_workload_vm_scope, classify_nvidia_advisory_os, fetch_nvd_nvidia_gpu_cves,
    is_nvidia_gpu_driver_advisory, NVD_CVE_API_BASE_URL, NVIDIA_GPU_SOURCE_FEED,
};
pub use nvidia_gpu_cve_feed::{
    build_nvidia_driver_cve_summary, infer_azure_nvidia_gpu_family, nvidia_driver_version_affected,
    parse_nvidia_driver_version,
};
mod security_csaf_catalog_p2;
pub use security_csaf_catalog_p2::fetch_security_unknown_vulns;
mod vulnerability_places;
pub use vulnerability_places::fetch_vulnerability_places;
mod security_vulns;
#[allow(unused_imports)]
use security_vulns::{
    classify_lineage_resource_type_and_domain, intern_dict, lineage_audit_action_label_ko,
    lineage_audit_concept_group, lineage_source_label_ko, MAX_OPERATIONAL_DOCS,
    MAX_UPLOAD_RAW_BYTES, MAX_VERSIONS_PER_DOC, OPERATIONAL_DOCS_KV_KEY,
};
pub use security_vulns::{fetch_lineage_graph, fetch_security_governance_posture};
mod document_upload_parser;
pub use document_upload_parser::{distill_document_to_causal_ontology, text_of_file};
#[allow(unused_imports)]
use document_upload_parser::{
    blocks_to_markdown, build_document_chunks, canonicalize_concept_id,
    classify_distilled_entity_kind, compute_line_diff_summary, decode_base64_bounded,
    extract_docx_content, extract_ooxml_slide_number, extract_pdf_content,
    extract_pdf_literal_strings, extract_pptx_content, extract_xml_tag_texts, inflate_raw_bounded,
    is_pdf_stream_boundary, is_safe_zip_entry_path, jaccard_similarity, markdown_to_blocks,
    mask_sensitive_text, mask_sensitive_text_ci_marker, normalize_document_stem,
    operational_docs_write_lock, read_zip_entries_bounded, scan_upload_security, sha256_hex_bytes,
    tokenize_for_similarity, xml_unescape_basic, BitReader, HuffTable, MAX_DISTILLED_EDGES,
    MAX_DISTILLED_ENTITIES, MAX_PDF_STREAMS, MAX_UNZIP_TOTAL_BYTES, MAX_ZIP_ENTRIES,
    MAX_ZIP_EXPANSION_RATIO, OPERATIONAL_DOCS_WRITE_LOCK,
};
mod document_ontology_projector;
pub use document_ontology_projector::{
    build_document_projection_sql_batch, build_document_purge_sql_batch,
    compute_deterministic_384_embedding, delete_operational_document,
    extract_prose_and_table_causal_links, invalidate_all_document_caches,
    reconcile_all_operational_documents_projections, spawn_document_projection_reconciler,
    sync_document_projection_atomic,
};
pub mod cross_subscription_graph;
mod document_causal_distiller;
pub use document_causal_distiller::{
    analyze_document_upload, commit_document_upload, distill_operational_document_now,
    fetch_governance_interview_queue, fetch_operational_documents_unified,
    infer_document_causal_ontology,
    revert_operational_document, save_operational_document, save_connected_document,
    toggle_operational_document_active,
};
#[allow(unused_imports)]
use document_causal_distiller::{
    extract_resource_group_from_id, extract_subscription_scope_from_id,
    format_user_doc_for_console, is_valid_sha256_hex, is_valid_user_doc_id,
    load_operational_documents_map,
    map_ontology_resource_to_security_node, persist_operational_documents_map, sanitize_doc_blocks,
    sanitize_doc_collection, sanitize_optional_ref_id, save_operational_document_with_upload_meta,
    stored_documents_to_change,
    MAX_CAUSAL_DFS_VISITS, MAX_CAUSAL_INFER_EDGES, MAX_CAUSAL_INFER_NODES,
    MAX_DOC_BLOCK_TEXT_CHARS, MAX_DOC_MARKDOWN_BYTES,
};
mod subscription_shield_projection;
pub use subscription_shield_projection::fetch_live_subscription_shield_projection;
pub(crate) use subscription_shield_projection::load_identity_access;

#[cfg(test)]
mod ontology_start_pg_tests;
#[cfg(test)]
mod lineage_flow_tests;
#[cfg(test)]
mod tests;
