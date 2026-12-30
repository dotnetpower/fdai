// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer: L6 | Domain: auto_healed
//! FDAI-QL declarative rule engine, CodeQL Models-as-Data (MaD) YAML/CSV loader,
//! CFG/Typestate/Interval abstract interpretation, and Bounded SMT Dead-Branch Veto.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod c_cpp_juliet_logic_quality_oracle;
pub mod c_cpp_juliet_memory_oracle;
pub mod c_cpp_juliet_security_oracle;
pub mod bash_realworld_oracle;
pub mod go_realworld_oracle;
pub mod rust_realworld_oracle;
pub mod rust_source_judge;
mod js_source_judge;
mod finding_context_judge;
mod credential_literal;
mod matched_literal;
mod shell_source_judge;
pub mod rust_value_text;
pub mod service_param_taint_oracle;
pub mod t2_spec_verifier;
pub mod bac_role_matrix;
pub mod ast_mutation_holdout;
pub mod hot_causal_js_export;
pub mod hot_causal_state_bridge;
pub mod web_handler_source_oracle;
pub mod hot_causal_closure;
pub mod hot_causal_crossfile;
pub mod hot_causal_bridge;
pub mod abstract_interp;
pub mod ac_prefilter;
pub mod c_cpp_sast_security;
pub mod causal_chokepoint;
pub mod causal_scm;
pub mod deobfuscate_normalize;
pub mod library_cve_security;
pub mod cross_file_inconsistency;
pub mod kernel_driver_0fp_bench;
pub mod ontology_attack_chain;
pub mod prepare_threat_model;
pub mod security_ontology;
pub mod srp_dispatch;
pub mod fdql_taint_compiler;
pub mod fdql_engine;
pub mod enterprise_zero_day_exploit_chain_resilience_security;
pub mod enterprise_devsecops_iac_terraform_helm_security;
pub mod enterprise_frontend_spa_mobile_webview_security;
pub mod enterprise_database_sql_nosql_storage_security;
pub mod enterprise_crypto_secrets_compliance_security;
pub mod enterprise_ai_agent_mcp_runtime_security;
pub mod enterprise_api_abuse_ratelimit_ssrf_security;
pub mod enterprise_cloud_iam_k8s_drift_security;
pub mod supply_chain_binary_sbom_vex_security;
pub mod enterprise_authz_session_business_logic_security;
pub mod deserialization_template_ssti_security;
pub mod enterprise_orm_di_reflection_security;
pub mod zerotrust_service_mesh_workload_id_security;
pub mod quantum_safe_pki_hsm_kms_security;
pub mod autonomous_tool_isolation_security;
pub mod go_sast_security;
pub mod graphql_grpc_realtime_api_security;
pub mod genai_rag_vector_finetune_security;
pub mod memory_concurrency_unsafe_security;
pub mod cicd_runner_ephemeral_security;
pub mod cicd_taint_flow;
pub mod research_live_dispatch;
pub mod multitenant_saas_isolation_security;
pub mod finops_governance_safety_security;
pub mod network_gateway_zerotrust_security;
pub mod artifact_provenance_signing_security;
pub mod mitre_attack_threat_intel;
pub mod policy_vault_database_security;
pub mod runtime_kernel_ebpf_security;
pub mod rust_sast_security;
pub mod observability_audit_security;
pub mod identity_iam_federation_security;
pub mod browser_wasm_client_security;
pub mod ledger_smart_contract_security;
pub mod embedded_iot_ot_security;
pub mod data_mlops_pipeline_security;
pub mod distributed_messaging_security;
pub mod data_privacy_compliance_security;
pub mod agentic_mcp_security;
pub mod polyglot_script_sast_security;
pub mod post_quantum_crypto_security;
pub mod mobile_serverless_security;
pub mod backend_framework_security;
pub mod supply_chain_security;
pub mod multicloud_iac_security;
pub mod cloud_iac_security;
pub mod crypto_protocol_security;
pub mod web_api_security;
pub mod ai_llm_security;
pub mod hot_causal_generalizer;
pub mod hot_causal_promoter;
pub mod hot_monitor;
pub mod interproc_sink_summary;
pub mod compliance;
pub mod engine;
pub mod mad_loader;
pub mod smt_veto;

pub use agentic_mcp_security::{
    evaluate_agentic_mcp_node, owasp_agentic_ai_coverage, AgenticMcpSecurityHit,
};
pub use ai_llm_security::{evaluate_ai_llm_node, owasp_llm_top10_coverage, AiSecurityHit};
pub use artifact_provenance_signing_security::{
    artifact_provenance_coverage, evaluate_artifact_provenance_node, ArtifactProvenanceHit,
};
pub use backend_framework_security::{evaluate_backend_framework_node, BackendFrameworkHit};
pub use browser_wasm_client_security::{
    browser_client_coverage, evaluate_browser_wasm_client_node, BrowserWasmClientHit,
};
pub use cloud_iac_security::{
    evaluate_cloud_iac_node, is_wave12_iac_candidate_line, CloudIacSecurityHit,
};
pub use crypto_protocol_security::{evaluate_crypto_protocol_node, CryptoProtocolHit};
pub use data_mlops_pipeline_security::{
    evaluate_data_mlops_node, mlops_pipeline_coverage, DataMlopsPipelineHit,
};
pub use data_privacy_compliance_security::{
    evaluate_data_privacy_node, regulatory_compliance_coverage, DataPrivacyComplianceHit,
};
pub use distributed_messaging_security::{
    distributed_resilience_coverage, evaluate_distributed_messaging_node, DistributedMessagingHit,
};
pub use embedded_iot_ot_security::{
    embedded_ot_coverage, evaluate_embedded_iot_ot_node, EmbeddedIotOtHit,
};
pub use finops_governance_safety_security::{
    evaluate_finops_safety_node, finops_safety_coverage, FinopsSafetyHit,
};
pub use multitenant_saas_isolation_security::{
    evaluate_multitenant_saas_node, multitenant_saas_coverage, MultiTenantHit,
};
pub use cicd_runner_ephemeral_security::{
    evaluate_cicd_runner_node, owasp_cicd_top10_coverage, CicdRunnerHit,
};
pub use memory_concurrency_unsafe_security::{
    evaluate_memory_concurrency_node, memory_concurrency_coverage, MemoryConcurrencyHit,
};
pub use genai_rag_vector_finetune_security::{
    evaluate_genai_rag_node, mitre_atlas_coverage, GenaiRagHit,
};
pub use graphql_grpc_realtime_api_security::{
    evaluate_realtime_api_node, realtime_api_coverage, RealtimeApiHit,
};
pub use zerotrust_service_mesh_workload_id_security::{
    evaluate_zerotrust_mesh_node, zerotrust_mesh_coverage, ZeroTrustMeshHit,
};
pub use quantum_safe_pki_hsm_kms_security::{
    evaluate_pki_kms_node, pki_kms_coverage, PkiKmsHit,
};
pub use autonomous_tool_isolation_security::{
    evaluate_tool_isolation_node, tool_isolation_coverage, ToolIsolationHit,
};
pub use deserialization_template_ssti_security::{
    deser_ssti_xxe_coverage, evaluate_deser_ssti_xxe_node, DeserSstiXxeHit,
};
pub use enterprise_authz_session_business_logic_security::{
    authz_business_logic_coverage, evaluate_authz_business_logic_node, AuthzBusinessLogicHit,
};
pub use enterprise_orm_di_reflection_security::{
    enterprise_orm_di_coverage, evaluate_enterprise_orm_di_reflection_node, EnterpriseOrmDiHit,
};
pub use supply_chain_binary_sbom_vex_security::{
    evaluate_supply_chain_sbom_vex_node, supply_chain_sbom_vex_coverage, SupplyChainSbomVexHit,
};
pub use enterprise_cloud_iam_k8s_drift_security::{
    cloud_iam_k8s_drift_coverage, evaluate_cloud_iam_k8s_drift_node, CloudIamK8sDriftHit,
};
pub use enterprise_api_abuse_ratelimit_ssrf_security::{
    api_abuse_ssrf_coverage, evaluate_api_abuse_ssrf_node, ApiAbuseSsrfHit,
};
pub use enterprise_ai_agent_mcp_runtime_security::{
    ai_agent_runtime_coverage, evaluate_ai_agent_runtime_node, AiAgentRuntimeHit,
};
pub use enterprise_crypto_secrets_compliance_security::{
    crypto_secrets_compliance_coverage, evaluate_crypto_secrets_compliance_node,
    CryptoSecretsComplianceHit,
};
pub use enterprise_database_sql_nosql_storage_security::{
    database_storage_coverage, evaluate_database_storage_node, DatabaseStorageHit,
};
pub use enterprise_frontend_spa_mobile_webview_security::{
    evaluate_frontend_spa_mobile_node, frontend_spa_mobile_coverage, FrontendSpaMobileHit,
};
pub use enterprise_devsecops_iac_terraform_helm_security::{
    devsecops_iac_helm_coverage, evaluate_devsecops_iac_helm_node, DevSecOpsIacHelmHit,
};
pub use fdql_engine::{
    builtin_fdql_enterprise_ruleset, builtin_realworld_production_fdql_ruleset,
    eval_wcoj_relational_taint, evaluate_fdql_ruleset, match_metavar_pattern,
    parse_fdql_or_semgrep_rules, FdqlMatch, FdqlRule, WcojRelationalHit,
};
pub use fdql_taint_compiler::{
    evaluate_fdql_taint_rules, parse_fdql_taint_rules, FdqlTaintFinding, FdqlTaintRule,
};
pub use enterprise_zero_day_exploit_chain_resilience_security::{
    evaluate_exploit_chain_resilience_node, exploit_chain_resilience_coverage,
    ExploitChainResilienceHit,
};
pub use identity_iam_federation_security::{
    evaluate_identity_iam_node, identity_iam_coverage, IdentityIamHit,
};
pub use ledger_smart_contract_security::{
    evaluate_ledger_smart_contract_node, ledger_smart_contract_coverage, LedgerSmartContractHit,
};
pub use mitre_attack_threat_intel::{
    compute_cvss4_estimate, evaluate_mitre_attack_node, map_cwe_to_mitre_attack,
    mitre_attack_coverage, Cvss4Estimate, MitreAttackHit, MitreAttackMapping,
};
pub use mobile_serverless_security::{
    evaluate_mobile_serverless_node, mobile_serverless_coverage, MobileServerlessHit,
};
pub use multicloud_iac_security::{
    evaluate_multicloud_iac_node, is_multicloud_iac_candidate_line, MultiCloudIacHit,
};
pub use network_gateway_zerotrust_security::{
    evaluate_network_gateway_node, network_gateway_coverage, NetworkGatewayHit,
};
pub use observability_audit_security::{
    evaluate_observability_audit_node, observability_audit_coverage, ObservabilityAuditHit,
};
pub use policy_vault_database_security::{
    evaluate_policy_vault_db_node, policy_vault_db_coverage, PolicyVaultDatabaseHit,
};
pub use post_quantum_crypto_security::{
    evaluate_post_quantum_crypto_node, pqc_readiness_taxonomy, PostQuantumCryptoHit,
};
pub use runtime_kernel_ebpf_security::{
    evaluate_runtime_kernel_ebpf_node, runtime_kernel_coverage, RuntimeKernelEbpfHit,
};
pub use supply_chain_security::{
    evaluate_supply_chain_node, is_supply_chain_candidate_line, SupplyChainSecurityHit,
};
pub use web_api_security::{evaluate_web_api_node, owasp_api_top10_coverage, WebApiSecurityHit};
pub use hot_monitor::{
    apply_tot_resweep_outcome, evaluate_finding_hot_meta, summarize_report_hot, FindingHotMeta,
    ReportHotSummary,
};
pub use compliance::{
    find_matching_suppression, lookup_cwe_meta, matches_rule_pack,
    parse_audited_inline_suppression, supported_rule_packs, CweComplianceMeta,
    InlineSuppressionDirective, SuppressedFindingRecord, CWE_COMPLIANCE_CATALOG,
};
pub use engine::{
    analyze_edb_with_rules, analyze_edb_with_rules_and_fdql, apply_audited_suppressions,
    default_flow_rules, AnalysisReport,
    AnalyzerFinding, FindingStep, FlowRuleSpec,
};
pub use mad_loader::{MadCatalog, MadEntry, MadEntryKind};
pub use smt_veto::{check_guards_satisfiable, is_node_chain_feasible, SmtVerdict};

#[cfg(test)]
mod lib_tests;
