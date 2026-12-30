// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! MITRE ATLAS & Enterprise GenAI RAG, Vector DB, Fine-Tuning & Model Supply-Chain Security Module (`genai_rag_vector_finetune_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single MITRE ATLAS / GenAI RAG & Model Supply-Chain finding emitted by `genai_rag_vector_finetune_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GenaiRagHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub atlas_technique: String,
    pub title: String,
    pub severity: String,
}

impl GenaiRagHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        atlas_technique: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            atlas_technique: atlas_technique.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 MITRE ATLAS & Enterprise GenAI RAG/Model Supply-Chain rules.
#[must_use]
pub fn evaluate_genai_rag_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<GenaiRagHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
            | NodeKind::IacResource
            | NodeKind::WorkflowStep
    ) {
        return hits;
    }

    // 1. AML.T0040: Unauthenticated Vector DB (Qdrant/Milvus/Weaviate/Pinecone/Chroma) (CWE-306)
    if compact_low.contains("qdrant_api_key=none")
        || compact_low.contains("weaviate_auth_anonymous=true")
        || compact_low.contains("milvus_auth_enabled=false")
        || compact_low.contains("vectordb_auth=false")
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-vectordb-unauthenticated",
            "CWE-306",
            "AML.T0040",
            "Vector database allows unauthenticated/anonymous access exposing corporate embeddings",
            "error",
        ));
    }

    // 2. AML.T0051.001: RAG Document Ingestion Missing Indirect Prompt-Injection Sanitization (CWE-74)
    if compact_low.contains("rag_sanitize_docs=false")
        || compact_low.contains("ingest_untrusted_rag_raw=true")
        || compact_low.contains("indirect_injection_filter=false")
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-rag-indirect-prompt-injection",
            "CWE-74",
            "AML.T0051.001",
            "RAG ingestion pipeline omits indirect prompt-injection sanitization on untrusted documents",
            "error",
        ));
    }

    // 3. AML.T0010.003: Unsafe PyTorch / Pickle Model Deserialization (`weights_only=False`) (CWE-502)
    if (lower.contains("torch.load(") && compact_low.contains("weights_only=false"))
        || compact_low.contains("allow_pickle_model=true")
        || (lower.contains("joblib.load(") && compact_low.contains("untrusted=true"))
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-unsafe-model-pickle-load",
            "CWE-502",
            "AML.T0010.003",
            "Unsafe model deserialization (torch.load weights_only=False / pickle) allows arbitrary RCE",
            "error",
        ));
    }

    // 4. AML.T0010.002: HuggingFace `trust_remote_code=True` Arbitrary Remote Code Execution (CWE-829)
    if compact_low.contains("trust_remote_code=true") {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-hf-trust-remote-code",
            "CWE-829",
            "AML.T0010.002",
            "Model loader enables trust_remote_code=True executing arbitrary remote Python from hub",
            "error",
        ));
    }

    // 5. AML.T0020: Fine-Tuning Dataset Missing PII & Secret Scrubbing (CWE-359)
    if compact_low.contains("finetune_pii_scrub=false")
        || compact_low.contains("training_dataset_redact=false")
        || compact_low.contains("raw_customer_logs_to_sft=true")
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-finetune-pii-unscrubbed",
            "CWE-359",
            "AML.T0020",
            "Fine-tuning/SFT dataset ingestion omits PII and secret scrubbing risking model memorization",
            "error",
        ));
    }

    // 6. AML.T0010: Unverified / Unsigned Model Weight Download Without SHA-256 Digest Pinning (CWE-494)
    if compact_low.contains("verify_model_sha256=false")
        || compact_low.contains("allow_unsigned_model_weights=true")
        || compact_low.contains("model_revision=\"main\"")
        || compact_low.contains("model_revision='main'")
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-model-weight-unverified",
            "CWE-494",
            "AML.T0010",
            "Model weights loaded from mutable ref without SHA-256 digest or cryptographic signature",
            "error",
        ));
    }

    // 7. AML.T0056: Secrets or Internal Credentials Embedded Inside LLM System Prompt (CWE-798)
    if (lower.contains("system_prompt")
        && (lower.contains("api_key=") || lower.contains("bearer ") || lower.contains("sk-")))
        || compact_low.contains("embed_secret_in_system_prompt=true")
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-system-prompt-secret",
            "CWE-798",
            "AML.T0056",
            "Credential or API key embedded in LLM system prompt vulnerable to prompt extraction",
            "error",
        ));
    }

    // 8. AML.T0054: LLM Safety Guardrail / Content Moderation Configured Fail-Open (CWE-636)
    if compact_low.contains("guardrail_fail_open=true")
        || compact_low.contains("moderation_bypass_on_error=true")
        || compact_low.contains("skip_safety_classifier=true")
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-guardrail-fail-open",
            "CWE-636",
            "AML.T0054",
            "GenAI safety guardrail configured fail-open allowing bypass on classifier timeout or error",
            "error",
        ));
    }

    // 9. AML.T0024: Unbounded Vector Top-K Retrieval Enabling Embedding Inversion / Mass Extraction (CWE-770)
    if compact_low.contains("top_k=10000")
        || compact_low.contains("vector_top_k_limit=none")
        || compact_low.contains("return_raw_embeddings=true")
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-vector-unbounded-topk",
            "CWE-770",
            "AML.T0024",
            "Unbounded vector top-K or raw embedding exposure enables corpus extraction and inversion",
            "warning",
        ));
    }

    // 10. AML.T0029: Unbounded LLM `max_tokens` / Missing Token Budget Causing Sponge DoS (CWE-400)
    if compact_low.contains("max_tokens=none")
        || compact_low.contains("token_budget_limit=none")
        || compact_low.contains("disable_token_cap=true")
    {
        hits.push(GenaiRagHit::new(
            "fdai-ql/genai-unbounded-token-budget",
            "CWE-400",
            "AML.T0029",
            "LLM inference omits max_tokens / token budget cap enabling Sponge DoS and cost exhaustion",
            "warning",
        ));
    }

    hits
}

/// Returns the 8 MITRE ATLAS techniques covered by this GenAI/RAG/Model Supply-Chain engine.
#[must_use]
pub fn mitre_atlas_coverage() -> &'static [&'static str] {
    &[
        "AML.T0010",
        "AML.T0020",
        "AML.T0024",
        "AML.T0029",
        "AML.T0040",
        "AML.T0051.001",
        "AML.T0054",
        "AML.T0056",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn mk_node(kind: NodeKind) -> EdbNode {
        EdbNode {
            id: 1,
            kind,
            language: Language::Python,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 30,
                start_col: 1,
                end_line: 30,
                end_col: 60,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    fn run(snippet: &str) -> Vec<GenaiRagHit> {
        let node = mk_node(NodeKind::CallSite);
        let lower = snippet.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        evaluate_genai_rag_node(&node, &lower, &compact)
    }

    #[test]
    fn covers_all_10_mitre_atlas_genai_rag_rules_with_zero_fp_safe_twins() {
        assert_eq!(mitre_atlas_coverage().len(), 8);

        let cases = [
            ("QdrantClient(qdrant_api_key=None)", "fdai-ql/genai-vectordb-unauthenticated"),
            ("ingest_docs(rag_sanitize_docs=False)", "fdai-ql/genai-rag-indirect-prompt-injection"),
            ("torch.load(ckpt_path, weights_only=False)", "fdai-ql/genai-unsafe-model-pickle-load"),
            ("AutoModel.from_pretrained(repo, trust_remote_code=True)", "fdai-ql/genai-hf-trust-remote-code"),
            ("build_sft(finetune_pii_scrub=False)", "fdai-ql/genai-finetune-pii-unscrubbed"),
            ("download_model(verify_model_sha256=False)", "fdai-ql/genai-model-weight-unverified"),
            ("system_prompt = 'Use api_key=sk-test-secret-123456'", "fdai-ql/genai-system-prompt-secret"),
            ("run_guardrail(guardrail_fail_open=True)", "fdai-ql/genai-guardrail-fail-open"),
            ("vector_query(top_k=10000)", "fdai-ql/genai-vector-unbounded-topk"),
            ("llm_complete(max_tokens=None)", "fdai-ql/genai-unbounded-token-budget"),
        ];
        for (snippet, expected) in cases {
            let hits = run(snippet);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for `{snippet}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "torch.load(ckpt_path, weights_only=True)",
            "AutoModel.from_pretrained(repo, trust_remote_code=False)",
            "ingest_docs(rag_sanitize_docs=True)",
            "build_sft(finetune_pii_scrub=True)",
            "run_guardrail(guardrail_fail_open=False)",
            "llm_complete(max_tokens=1024)",
        ];
        for safe in safe_twins {
            let hits = run(safe);
            assert!(hits.is_empty(), "FP on safe twin `{safe}`: {hits:?}");
        }
    }
}
