// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part4_wave12_srp_dispatch` split from `engine`.

#[allow(unused_imports)]
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch_wave12_srp_engines(
    srp_mask: u64,
    edb: &CodeEdb,
    ctx: &StructuralEvalCtx<'_>,
    node: &analyzer_edb::EdbNode,
    lower: &str,
    compact_node_low: &str,
    raw_snip: &str,
    deobf_norm: &str,
    snip: &str,
    fn_has_build_rs_ctx: &BTreeSet<u32>,
    fn_has_safe_spel_ctx: &BTreeSet<u32>,
    seen_ids: &mut BTreeSet<String>,
    findings: &mut Vec<AnalyzerFinding>,
) {
    let _ = (raw_snip, deobf_norm);
        if (srp_mask & crate::srp_dispatch::BIT_AI_LLM_SECURITY) != 0 {
            for hit in crate::ai_llm_security::evaluate_ai_llm_node(node, lower, compact_node_low) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_WEB_API_SECURITY) != 0 {
            for hit in crate::web_api_security::evaluate_web_api_node(node, lower, compact_node_low) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_CRYPTO_PROTOCOL_SECURITY) != 0 {
            for hit in crate::crypto_protocol_security::evaluate_crypto_protocol_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_CLOUD_IAC_SECURITY) != 0 {
            for hit in crate::cloud_iac_security::evaluate_cloud_iac_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }

        // Wave-13 Modular SRP Security Engines: Multi-Cloud IaC/Mesh, Supply-Chain/Multi-CI, Modern Backend Frameworks, Mobile/Serverless/Secrets
        if (srp_mask & crate::srp_dispatch::BIT_MULTICLOUD_IAC_SECURITY) != 0 {
            for hit in crate::multicloud_iac_security::evaluate_multicloud_iac_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_SUPPLY_CHAIN_SECURITY) != 0 {
            for hit in crate::supply_chain_security::evaluate_supply_chain_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_BACKEND_FRAMEWORK_SECURITY) != 0 {
            for hit in crate::backend_framework_security::evaluate_backend_framework_node(
                node,
                lower,
                compact_node_low,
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
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_MOBILE_SERVERLESS_SECURITY) != 0 {
            for hit in crate::mobile_serverless_security::evaluate_mobile_serverless_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }

        // Wave-14 Modular SRP Security Engines: NIST PQC/CBOM, Agentic AI/MCP (ASI01..10), Data Privacy/PCI/GDPR/HIPAA, Distributed Messaging/Resilience
        if (srp_mask & crate::srp_dispatch::BIT_POST_QUANTUM_CRYPTO_SECURITY) != 0 {
            for hit in crate::post_quantum_crypto_security::evaluate_post_quantum_crypto_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_AGENTIC_MCP_SECURITY) != 0 {
            for hit in crate::agentic_mcp_security::evaluate_agentic_mcp_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_DATA_PRIVACY_COMPLIANCE_SECURITY) != 0 {
            for hit in crate::data_privacy_compliance_security::evaluate_data_privacy_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_DISTRIBUTED_MESSAGING_SECURITY) != 0 {
            for hit in crate::distributed_messaging_security::evaluate_distributed_messaging_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }

        // Wave-15 Modular SRP Security Engines: Data/MLOps Pipelines, Embedded/IoT/OT, Smart-Contract/Ledger, Browser/WASM/Client
        if (srp_mask & crate::srp_dispatch::BIT_DATA_MLOPS_PIPELINE_SECURITY) != 0 {
            for hit in crate::data_mlops_pipeline_security::evaluate_data_mlops_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_EMBEDDED_IOT_OT_SECURITY) != 0 {
            for hit in crate::embedded_iot_ot_security::evaluate_embedded_iot_ot_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_LEDGER_SMART_CONTRACT_SECURITY) != 0 {
            for hit in crate::ledger_smart_contract_security::evaluate_ledger_smart_contract_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_BROWSER_WASM_CLIENT_SECURITY) != 0 {
            for hit in crate::browser_wasm_client_security::evaluate_browser_wasm_client_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }

        // Wave-16 Modular SRP Security Engines: Enterprise IAM/Federation, Observability/SIEM/Audit, Runtime/Kernel/eBPF, OPA/Vault/Database
        if (srp_mask & crate::srp_dispatch::BIT_IDENTITY_IAM_FEDERATION_SECURITY) != 0 {
            for hit in crate::identity_iam_federation_security::evaluate_identity_iam_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_OBSERVABILITY_AUDIT_SECURITY) != 0 {
            for hit in crate::observability_audit_security::evaluate_observability_audit_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_RUNTIME_KERNEL_EBPF_SECURITY) != 0 {
            for hit in crate::runtime_kernel_ebpf_security::evaluate_runtime_kernel_ebpf_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_POLICY_VAULT_DATABASE_SECURITY) != 0 {
            for hit in crate::policy_vault_database_security::evaluate_policy_vault_db_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }

        // Wave-17 Modular SRP Security Engines: MITRE ATT&CK v16 / CVSS4, Artifact Provenance/Signing, Network Gateway/WAF/mTLS, FinOps/7-Safeguards
        if (srp_mask & crate::srp_dispatch::BIT_MITRE_ATTACK_THREAT_INTEL) != 0 {
            for hit in crate::mitre_attack_threat_intel::evaluate_mitre_attack_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ARTIFACT_PROVENANCE_SIGNING_SECURITY) != 0 {
            for hit in crate::artifact_provenance_signing_security::evaluate_artifact_provenance_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_NETWORK_GATEWAY_ZEROTRUST_SECURITY) != 0 {
            for hit in crate::network_gateway_zerotrust_security::evaluate_network_gateway_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_FINOPS_GOVERNANCE_SAFETY_SECURITY) != 0 {
            for hit in crate::finops_governance_safety_security::evaluate_finops_safety_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_MULTITENANT_SAAS_ISOLATION_SECURITY) != 0 {
            for hit in crate::multitenant_saas_isolation_security::evaluate_multitenant_saas_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_CICD_RUNNER_EPHEMERAL_SECURITY) != 0 {
            for hit in crate::cicd_runner_ephemeral_security::evaluate_cicd_runner_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        for hit in crate::research_live_dispatch::evaluate_live_research_node(node, raw_snip, lower) {
            push_structural_finding(
                edb,
                node,
                &hit.rule_id,
                &hit.cwe_id,
                &hit.title,
                &hit.severity,
                seen_ids,
                findings,
            );
        }
        if (srp_mask & crate::srp_dispatch::BIT_MEMORY_CONCURRENCY_UNSAFE_SECURITY) != 0 {
            for hit in crate::memory_concurrency_unsafe_security::evaluate_memory_concurrency_node(
                node,
                lower,
                compact_node_low,
            ) {
                if hit.rule_id == "fdai-ql/mem-alloc-integer-overflow"
                    && node.language == Language::CCpp
                {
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
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_GENAI_RAG_VECTOR_FINETUNE_SECURITY) != 0 {
            for hit in crate::genai_rag_vector_finetune_security::evaluate_genai_rag_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_GRAPHQL_GRPC_REALTIME_API_SECURITY) != 0 {
            for hit in crate::graphql_grpc_realtime_api_security::evaluate_realtime_api_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ZEROTRUST_SERVICE_MESH_WORKLOAD_ID_SECURITY) != 0 {
            for hit in crate::zerotrust_service_mesh_workload_id_security::evaluate_zerotrust_mesh_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_QUANTUM_SAFE_PKI_HSM_KMS_SECURITY) != 0 {
            for hit in crate::quantum_safe_pki_hsm_kms_security::evaluate_pki_kms_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_AUTONOMOUS_TOOL_ISOLATION_SECURITY) != 0 {
            for hit in crate::autonomous_tool_isolation_security::evaluate_tool_isolation_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        // Wave-21 Modular SRP Enterprise Engines: ORM/DI/Reflection, Deser/SSTI/XXE, AuthZ/Business-Logic, Supply-Chain/SBOM/VEX
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_ORM_DI_REFLECTION_SECURITY) != 0 {
            for hit in crate::enterprise_orm_di_reflection_security::evaluate_enterprise_orm_di_reflection_node(
                node,
                lower,
                compact_node_low,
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
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_DESERIALIZATION_TEMPLATE_SSTI_SECURITY) != 0 {
            for hit in crate::deserialization_template_ssti_security::evaluate_deser_ssti_xxe_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_AUTHZ_SESSION_BUSINESS_LOGIC_SECURITY) != 0 {
            for hit in crate::enterprise_authz_session_business_logic_security::evaluate_authz_business_logic_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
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
                seen_ids,
                findings,
            );
        }
        if (srp_mask & crate::srp_dispatch::BIT_SUPPLY_CHAIN_BINARY_SBOM_VEX_SECURITY) != 0 {
            for hit in crate::supply_chain_binary_sbom_vex_security::evaluate_supply_chain_sbom_vex_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        // Wave-22 Modular SRP Enterprise Engines: Cloud IAM/K8s Drift, API Abuse/SSRF/Upload, AI Agent/MCP Runtime, Enterprise Crypto/Secrets/Compliance
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_CLOUD_IAM_K8S_DRIFT_SECURITY) != 0 {
            for hit in crate::enterprise_cloud_iam_k8s_drift_security::evaluate_cloud_iam_k8s_drift_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_API_ABUSE_RATELIMIT_SSRF_SECURITY) != 0 {
            for hit in crate::enterprise_api_abuse_ratelimit_ssrf_security::evaluate_api_abuse_ssrf_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_AI_AGENT_MCP_RUNTIME_SECURITY) != 0 {
            for hit in crate::enterprise_ai_agent_mcp_runtime_security::evaluate_ai_agent_runtime_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_CRYPTO_SECRETS_COMPLIANCE_SECURITY) != 0 {
            for hit in crate::enterprise_crypto_secrets_compliance_security::evaluate_crypto_secrets_compliance_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        // Wave-23 Modular SRP Enterprise Engines: DB/Storage, Frontend SPA/Mobile, DevSecOps IaC/Helm, Zero-Day Exploit-Chain Resilience
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_DATABASE_SQL_NOSQL_STORAGE_SECURITY) != 0 {
            for hit in crate::enterprise_database_sql_nosql_storage_security::evaluate_database_storage_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_FRONTEND_SPA_MOBILE_WEBVIEW_SECURITY) != 0 {
            for hit in crate::enterprise_frontend_spa_mobile_webview_security::evaluate_frontend_spa_mobile_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_DEVSECOPS_IAC_TERRAFORM_HELM_SECURITY) != 0 {
            for hit in crate::enterprise_devsecops_iac_terraform_helm_security::evaluate_devsecops_iac_helm_node(
                node,
                snip,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
        if (srp_mask & crate::srp_dispatch::BIT_ENTERPRISE_ZERO_DAY_EXPLOIT_CHAIN_RESILIENCE_SECURITY) != 0 {
            for hit in crate::enterprise_zero_day_exploit_chain_resilience_security::evaluate_exploit_chain_resilience_node(
                node,
                lower,
                compact_node_low,
            ) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    seen_ids,
                    findings,
                );
            }
        }
}
