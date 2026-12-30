// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! OWASP LLM Top 10 (2025) 10/10 & ML Supply-Chain Security Module (`ai_llm_security`).
//! Layer: L6/L7 | Domain: autonomous_synth/ai_llm_security
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single AI/LLM or ML supply-chain security finding emitted by `ai_llm_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiSecurityHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub owasp_llm_id: String,
    pub title: String,
    pub severity: String,
}

impl AiSecurityHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        owasp_llm_id: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            owasp_llm_id: owasp_llm_id.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against all OWASP LLM Top 10 (2025) (LLM01..LLM10) and ML deserialization rules.
/// Safe-Twin verified: explicit guard/safe options (`trust_remote_code=False`, `allow_pickle=False`,
/// `safe_mode=True`, `filter=`, `max_tokens=`, `redact`, `approval_required=True`) produce 0 false positives.
#[must_use]
pub fn evaluate_ai_llm_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<AiSecurityHit> {
    let mut hits = Vec::new();
    if !matches!(
        node.kind,
        NodeKind::CallSite
            | NodeKind::AllocSite
            | NodeKind::FieldAccess
            | NodeKind::Var
            | NodeKind::Expr
            | NodeKind::Return
    ) {
        return hits;
    }

    // LLM01:2025 — Indirect Prompt Injection (untrusted RAG/web/tool text interpolated into system prompt)
    let touches_system_prompt = lower.contains("system_prompt")
        || lower.contains("system_instruction")
        || lower.contains("role\":\"system")
        || lower.contains("role':'system")
        || lower.contains("rules: {")
        || lower.contains("system: {");
    let interpolates_untrusted_context = lower.contains("rag_doc")
        || lower.contains("retrieved_context")
        || lower.contains("web_content")
        || lower.contains("tool_output")
        || lower.contains("user_input");
    let has_prompt_guard = lower.contains("sanitize_prompt")
        || lower.contains("escape_prompt")
        || lower.contains("delimit_untrusted")
        || lower.contains("prompt_guard");
    if touches_system_prompt && interpolates_untrusted_context && !has_prompt_guard {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-indirect-prompt-injection",
            "CWE-74",
            "LLM01:2025",
            "Untrusted RAG/web/tool content interpolated into LLM system prompt without isolation",
            "error",
        ));
    }

    // LLM02:2025 — Sensitive Information Disclosure (PII/secrets sent to LLM prompt without redaction)
    let is_llm_call = lower.contains("completions.create")
        || lower.contains("messages.create")
        || lower.contains("generate_content")
        || lower.contains("llm.invoke")
        || lower.contains("chat_model.invoke");
    let sends_sensitive = lower.contains("credit_card")
        || lower.contains("customer_ssn")
        || lower.contains("private_key")
        || lower.contains("raw_password")
        || lower.contains("customer_pii");
    let has_redaction = lower.contains("redact")
        || lower.contains("mask_pii")
        || lower.contains("anonymize");
    if is_llm_call && sends_sensitive && !has_redaction {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-sensitive-info-disclosure",
            "CWE-200",
            "LLM02:2025",
            "Sensitive PII or secret fields transmitted directly to LLM prompt without redaction",
            "error",
        ));
    }

    // LLM03:2025 — Supply Chain (`trust_remote_code=True` in HuggingFace model loading)
    if compact_low.contains("trust_remote_code=true") {
        hits.push(AiSecurityHit::new(
            "fdai-ql/ml-trust-remote-code",
            "CWE-829",
            "LLM03:2025",
            "ML model loader sets trust_remote_code=True allowing arbitrary remote Python execution",
            "error",
        ));
    }

    // LLM03:2025 — Unsafe ML Deserialization (`numpy.load(allow_pickle=True)`, `keras safe_mode=False`, LangChain dangerous deser)
    let unsafe_numpy = (lower.contains("np.load(") || lower.contains("numpy.load("))
        && compact_low.contains("allow_pickle=true");
    let unsafe_keras =
        lower.contains("load_model(") && compact_low.contains("safe_mode=false");
    let unsafe_langchain = compact_low.contains("allow_dangerous_deserialization=true");
    if unsafe_numpy || unsafe_keras || unsafe_langchain {
        hits.push(AiSecurityHit::new(
            "fdai-ql/ml-unsafe-model-deserialization",
            "CWE-502",
            "LLM03:2025",
            "Unsafe ML artifact deserialization enabled (allow_pickle=True / safe_mode=False / dangerous_deserialization)",
            "error",
        ));
    }

    // LLM04:2025 — Data & Model Poisoning (unvalidated external/user data fed to fine-tune or corpus ingestion)
    let is_training_sink = lower.contains("fine_tuning.jobs.create")
        || lower.contains("finetuning.jobs.create")
        || lower.contains("train_on_feedback(")
        || lower.contains("ingest_untrusted_corpus(");
    let has_data_vetting = lower.contains("verify_provenance")
        || lower.contains("moderate_dataset")
        || lower.contains("vetted_dataset")
        || lower.contains("signed_manifest");
    if is_training_sink && !has_data_vetting {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-training-data-poisoning",
            "CWE-345",
            "LLM04:2025",
            "LLM fine-tuning or training ingestion lacks dataset provenance and poisoning verification",
            "warning",
        ));
    }

    // LLM05:2025 — Improper Output Handling (raw LLM completion passed to eval/exec/shell/DOM/SQL)
    let has_llm_output_expr = lower.contains("choices[0].message.content")
        || lower.contains("llm_output")
        || lower.contains("model_response")
        || lower.contains("completion.text");
    let dangerous_output_sink = lower.contains("eval(")
        || lower.contains("exec(")
        || lower.contains("os.system(")
        || lower.contains("subprocess.")
        || lower.contains("innerhtml")
        || lower.contains("dangerouslysetinnerhtml")
        || lower.contains("cursor.execute(");
    let has_output_escape = lower.contains("dompurify")
        || lower.contains("bleach.clean")
        || lower.contains("html.escape")
        || lower.contains("ast.literal_eval");
    if has_llm_output_expr && dangerous_output_sink && !has_output_escape {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-improper-output-handling",
            "CWE-94",
            "LLM05:2025",
            "Unvalidated LLM completion output passed directly to code, shell, SQL, or DOM sink",
            "error",
        ));
    }

    // LLM06:2025 — Excessive Agency (autonomous agent/MCP tool execution with disabled human approval or wildcard tools)
    let excessive_agency = compact_low.contains("auto_approve=true")
        || compact_low.contains("human_approval=false")
        || compact_low.contains("allow_all_tools=true")
        || compact_low.contains("allow_dangerous_tools=true")
        || compact_low.contains("tools=[\"*\"")
        || compact_low.contains("tools=['*'");
    let has_hitl_guard = compact_low.contains("approval_required=true")
        || compact_low.contains("require_human_approval=true");
    if excessive_agency && !has_hitl_guard {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-excessive-agency",
            "CWE-285",
            "LLM06:2025",
            "Autonomous LLM agent or MCP tool grants unrestricted or unapproved execution authority",
            "error",
        ));
    }

    // LLM07:2025 — System Prompt Leakage (exposing system prompt in HTTP response or client payload)
    let returns_to_client = lower.contains("res.json(")
        || lower.contains("jsonify(")
        || lower.contains("httpresponse(")
        || lower.contains("return {");
    if returns_to_client
        && (lower.contains("system_prompt") || lower.contains("system_instructions"))
        && !lower.contains("redact")
    {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-system-prompt-leakage",
            "CWE-200",
            "LLM07:2025",
            "Internal LLM system prompt or instruction template returned in client-facing response",
            "warning",
        ));
    }

    // LLM08:2025 — Vector & Embedding Weaknesses (multi-tenant vector query missing tenant/ACL filter)
    let is_vector_query = lower.contains("similarity_search(")
        || lower.contains("vector_store.search(")
        || lower.contains("qdrant.search(")
        || lower.contains("pinecone.query(")
        || lower.contains("chroma.query(");
    let has_tenant_filter = lower.contains("filter=")
        || lower.contains("filter:")
        || lower.contains("namespace=")
        || lower.contains("namespace:")
        || lower.contains("where=")
        || lower.contains("tenant_id");
    if is_vector_query && !has_tenant_filter {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-vector-tenant-isolation",
            "CWE-284",
            "LLM08:2025",
            "Vector/RAG similarity search omits tenant namespace or ACL metadata filter (cross-tenant leak risk)",
            "warning",
        ));
    }

    // LLM09:2025 — Misinformation / Ungrounded High-Stakes Automation
    let ungrounded_flag = compact_low.contains("grounding=false")
        || compact_low.contains("verify_citations=false")
        || compact_low.contains("skip_fact_check=true");
    if ungrounded_flag {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-ungrounded-misinformation",
            "CWE-754",
            "LLM09:2025",
            "LLM output grounding or citation verification explicitly disabled for automated decisioning",
            "warning",
        ));
    }

    // LLM10:2025 — Unbounded Consumption (LLM generation call disabling max_tokens or setting unbounded limit)
    let unbounded_tokens = is_llm_call
        && (compact_low.contains("max_tokens=none")
            || compact_low.contains("max_tokens=0")
            || compact_low.contains("max_tokens:null")
            || (!lower.contains("max_tokens")
                && !lower.contains("max_completion_tokens")
                && !lower.contains("max_output_tokens")));
    if unbounded_tokens {
        hits.push(AiSecurityHit::new(
            "fdai-ql/llm-unbounded-consumption",
            "CWE-400",
            "LLM10:2025",
            "LLM generation call omits explicit max_tokens / output cap enabling token-exhaustion DoS",
            "warning",
        ));
    }

    hits
}

/// Returns the complete list of OWASP LLM Top 10 (2025) categories covered by FDAI (10/10).
#[must_use]
pub fn owasp_llm_top10_coverage() -> &'static [&'static str] {
    &[
        "LLM01:2025",
        "LLM02:2025",
        "LLM03:2025",
        "LLM04:2025",
        "LLM05:2025",
        "LLM06:2025",
        "LLM07:2025",
        "LLM08:2025",
        "LLM09:2025",
        "LLM10:2025",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn fake_node() -> EdbNode {
        EdbNode {
            id: 1,
            kind: NodeKind::CallSite,
            language: Language::Python,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 10,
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

    #[test]
    fn covers_all_10_owasp_llm_categories_with_zero_fp_safe_twins() {
        assert_eq!(owasp_llm_top10_coverage().len(), 10);

        let samples = [
            ("system_prompt = f'Help: {retrieved_context}'", "LLM01:2025"),
            ("client.chat.completions.create(model='gpt-4o', max_tokens=512, messages=customer_pii)", "LLM02:2025"),
            ("AutoModel.from_pretrained('org/model', trust_remote_code=True)", "LLM03:2025"),
            ("np.load(path, allow_pickle=True)", "LLM03:2025"),
            ("client.fine_tuning.jobs.create(training_file=raw_uploads)", "LLM04:2025"),
            ("eval(choices[0].message.content)", "LLM05:2025"),
            ("AgentExecutor(tools=['*'], auto_approve=True)", "LLM06:2025"),
            ("return jsonify({'system_prompt': SYSTEM_PROMPT})", "LLM07:2025"),
            ("vector_store.search(query_vec, top_k=5)", "LLM08:2025"),
            ("run_advisor(prompt, verify_citations=False)", "LLM09:2025"),
            ("client.chat.completions.create(model='gpt-4o', messages=msgs)", "LLM10:2025"),
        ];
        for (code, expected_llm) in samples {
            let n = fake_node();
            let low = code.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_ai_llm_node(&n, &low, &compact);
            assert!(
                hits.iter().any(|h| h.owasp_llm_id == expected_llm),
                "expected {expected_llm} for: {code}"
            );
        }

        // Safe-Twins MUST yield 0 FP
        let safe_twins = [
            "AutoModel.from_pretrained('org/model', trust_remote_code=False)",
            "np.load(path, allow_pickle=False)",
            "keras.models.load_model(path, safe_mode=True)",
            "vector_store.search(query_vec, top_k=5, filter={'tenant_id': tenant_id})",
            "client.chat.completions.create(model='gpt-4o', messages=redact(msgs), max_tokens=512)",
            "system_prompt = delimit_untrusted(retrieved_context)",
        ];
        for safe in safe_twins {
            let n = fake_node();
            let low = safe.to_ascii_lowercase();
            let compact = low.replace(' ', "");
            let hits = evaluate_ai_llm_node(&n, &low, &compact);
            assert!(hits.is_empty(), "Safe-Twin produced FP for `{safe}`: {hits:?}");
        }
    }
}

