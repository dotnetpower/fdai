// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Enterprise AI Agent, Multi-Agent & MCP Runtime Security Module (`enterprise_ai_agent_mcp_runtime_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Enterprise AI Agent / MCP Runtime finding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiAgentRuntimeHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub category: String,
    pub title: String,
    pub severity: String,
    pub redact_snippet: bool,
}

impl AiAgentRuntimeHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        category: &str,
        title: &str,
        severity: &str,
        redact_snippet: bool,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            category: category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            redact_snippet,
        }
    }
}

/// Evaluates an `EdbNode` against 10 Enterprise AI Agent & MCP Runtime Security rules (0-FP Safe-Twin guarded).
#[must_use]
pub fn evaluate_ai_agent_runtime_node(
    node: &EdbNode,
    raw_snip: &str,
    lower: &str,
    compact_low: &str,
) -> Vec<AiAgentRuntimeHit> {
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
    if lower.contains("contains(") || lower.contains("fdai-ql/") || lower.contains(".test(") {
        return hits;
    }

    // 1. Unverified Dynamic MCP Tool Schema Drift (Rug-Pull, CWE-345)
    if compact_low.contains("pin_tool_schema_sha256=false")
        || compact_low.contains("allow_remote_tool_schema_drift=true")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-unverified-tool-schema-drift",
            "CWE-345",
            "AGENT-MCP-PINNING",
            "MCP tool registry accepts remote schema mutations without SHA-256 digest pinning (tool rug-pull)",
            "error",
            false,
        ));
    }

    // 2. Cross-Session Vector/Memory Store Query Without Tenant/Session Filter (CWE-200)
    if compact_low.contains("memory_filter_session_id=false")
        || compact_low.contains("share_agent_memory_across_tenants=true")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-cross-session-memory-leak",
            "CWE-200",
            "AGENT-MEMORY-ISOLATION",
            "Agent memory/vector retrieval omits mandatory session_id/tenant_id isolation filter",
            "error",
            false,
        ));
    }

    // 3. System Prompt or Raw LLM Trace Leaked in HTTP Error Response (CWE-209)
    if compact_low.contains("expose_system_prompt_in_error=true")
        || compact_low.contains("return_raw_llm_trace=true")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-prompt-leak-error-stack",
            "CWE-209",
            "AGENT-PROMPT-LEAK",
            "HTTP error handler leaks raw system prompt or LLM provider trace to external callers",
            "warning",
            false,
        ));
    }

    // 4. Unbounded Multi-Agent Recursion / Subagent Fan-Out (CWE-674)
    if compact_low.contains("max_agent_fanout=0")
        || compact_low.contains("max_agent_fanout=none")
        || compact_low.contains("allow_unbounded_subagents=true")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-unbounded-recursion-fanout",
            "CWE-674",
            "AGENT-FANOUT-CAP",
            "Multi-agent orchestration lacks max_fanout/recursion depth cap enabling runaway cost/DoS loop",
            "error",
            false,
        ));
    }

    // 5. LLM Code Interpreter Running Without Seccomp/Network Isolation (CWE-250)
    if compact_low.contains("code_interpreter_seccomp=false")
        || compact_low.contains("code_interpreter_network=\"host\"")
        || compact_low.contains("code_interpreter_network='host'")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-code-interpreter-no-seccomp",
            "CWE-250",
            "AGENT-CODE-EXEC",
            "Agent code interpreter runs without seccomp/network=none sandbox isolation",
            "error",
            false,
        ));
    }

    // 6. Remote Model Weights / LoRA Download Without SHA-256 Digest Verification (CWE-494)
    if compact_low.contains("verify_weight_sha256=false")
        || compact_low.contains("skip_model_checksum=true")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-model-weight-unverified-url",
            "CWE-494",
            "AGENT-MODEL-INTEGRITY",
            "Remote GGUF/safetensors/LoRA weights loaded without SHA-256 cryptographic digest verification",
            "error",
            false,
        ));
    }

    // 7. Untrusted LLM Markdown Rendered With Raw HTML / External Beacon Exfil (CWE-79)
    if compact_low.contains("allow_dangerous_html=true")
        || compact_low.contains("allow_dangerous_html:true")
        || compact_low.contains("render_llm_raw_html=true")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-rag-indirect-markdown-exfil",
            "CWE-79",
            "AGENT-MARKDOWN-XSS",
            "Untrusted LLM Markdown rendered with raw HTML enabled allowing XSS and image-beacon exfiltration",
            "error",
            false,
        ));
    }

    // 8. MCP Stdio Server Spawned via Shell Interpolation (CWE-78)
    if (lower.contains("mcp_stdio") || lower.contains("spawn_mcp_server"))
        && (compact_low.contains("shell=true") || compact_low.contains("shell:true"))
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-mcp-stdio-shell-inject",
            "CWE-78",
            "AGENT-MCP-STDIO",
            "MCP stdio server spawned with shell=true enabling argument/environment command injection",
            "error",
            false,
        ));
    }

    // 9. Raw Credential Logged in MCP Tool Execution Trace (Strictly Redacted!, CWE-532)
    if (compact_low.contains("log_raw_tool_headers=true")
        || compact_low.contains("redact_tool_secrets=false"))
        && raw_snip.len() >= 18
        && !lower.contains("example")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-credential-in-tool-trace",
            "CWE-532",
            "AGENT-TRACE-REDACTION",
            "MCP tool trace logger disables secret redaction exposing Authorization/API keys (redacted)",
            "error",
            true,
        ));
    }

    // 10. Autonomous Self-Approval Bypassing Distinct Human Approver Identity (CWE-863)
    if compact_low.contains("allow_self_approval=true")
        || compact_low.contains("auto_approve_destructive=true")
        || compact_low.contains("approver_equals_executor=true")
    {
        hits.push(AiAgentRuntimeHit::new(
            "fdai-ql/ai-agent-autonomous-approve-self",
            "CWE-863",
            "AGENT-HITL-SEPARATION",
            "Autonomous agent permits self-approval or destructive auto-approval violating human/executor separation",
            "error",
            false,
        ));
    }

    hits
}

/// Returns the 6 Enterprise AI Agent & MCP Runtime Security coverage categories.
#[must_use]
pub fn ai_agent_runtime_coverage() -> &'static [&'static str] {
    &[
        "AGENT-MCP-SCHEMA-PINNING",
        "AGENT-MEMORY-ISOLATION",
        "AGENT-FANOUT-CODE-SANDBOX",
        "AGENT-MODEL-WEIGHT-DIGEST",
        "AGENT-MARKDOWN-STDIO-SAFETY",
        "AGENT-HITL-TRACE-REDACTION",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn test_node() -> EdbNode {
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
    fn covers_all_10_ai_agent_runtime_rules_with_redaction_and_zero_fp_safe_twins() {
        assert_eq!(ai_agent_runtime_coverage().len(), 6);
        let n = test_node();
        let vuln_cases = [
            ("mcp_reg(pin_tool_schema_sha256=False)", "fdai-ql/ai-agent-unverified-tool-schema-drift", false),
            ("mem_store(memory_filter_session_id=False)", "fdai-ql/ai-agent-cross-session-memory-leak", false),
            ("err_cfg(expose_system_prompt_in_error=True)", "fdai-ql/ai-agent-prompt-leak-error-stack", false),
            ("orchestrator(max_agent_fanout=None)", "fdai-ql/ai-agent-unbounded-recursion-fanout", false),
            ("sandbox(code_interpreter_seccomp=False)", "fdai-ql/ai-agent-code-interpreter-no-seccomp", false),
            ("load_weights(url, verify_weight_sha256=False)", "fdai-ql/ai-agent-model-weight-unverified-url", false),
            ("markdown_render(reply, allow_dangerous_html=True)", "fdai-ql/ai-agent-rag-indirect-markdown-exfil", false),
            ("spawn_mcp_server(cmd, shell=True)", "fdai-ql/ai-agent-mcp-stdio-shell-inject", false),
            ("trace_cfg(log_raw_tool_headers=True)", "fdai-ql/ai-agent-credential-in-tool-trace", true),
            ("hil_policy(auto_approve_destructive=True)", "fdai-ql/ai-agent-autonomous-approve-self", false),
        ];
        for (src, expected_rule, expect_redact) in vuln_cases {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_ai_agent_runtime_node(&n, src, &low, &low.replace(' ', ""));
            let found = hits.iter().find(|h| h.rule_id == expected_rule);
            assert!(found.is_some(), "expected `{expected_rule}` for `{src}`, got {hits:?}");
            if let Some(h) = found {
                assert_eq!(h.redact_snippet, expect_redact);
            }
        }

        let safe_twins = [
            "mcp_reg(pin_tool_schema_sha256=True)",
            "mem_store(memory_filter_session_id=True, tenant_id=tid)",
            "err_cfg(expose_system_prompt_in_error=False)",
            "orchestrator(max_agent_fanout=2, max_depth=3)",
            "sandbox(code_interpreter_seccomp=True, network='none')",
            "load_weights(url, verify_weight_sha256=True, expected_sha=digest)",
            "markdown_render(reply, allow_dangerous_html=False)",
            "spawn_mcp_server(argv, shell=False)",
            "trace_cfg(log_raw_tool_headers=False, redact_tool_secrets=True)",
            "hil_policy(auto_approve_destructive=False, require_distinct_human=True)",
        ];
        for src in safe_twins {
            let low = src.to_ascii_lowercase();
            let hits = evaluate_ai_agent_runtime_node(&n, src, &low, &low.replace(' ', ""));
            assert!(hits.is_empty(), "unexpected FP for safe twin `{src}`: {hits:?}");
        }
    }
}
