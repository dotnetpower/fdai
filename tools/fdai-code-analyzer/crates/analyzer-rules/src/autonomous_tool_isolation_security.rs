// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Autonomous Agent, Computer-Use, Browser-Use & Tool Isolation Security Module (`autonomous_tool_isolation_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single Autonomous Agent or Computer-Use Isolation finding emitted by `autonomous_tool_isolation_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolIsolationHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub isolation_domain: String,
    pub title: String,
    pub severity: String,
}

impl ToolIsolationHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        isolation_domain: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            isolation_domain: isolation_domain.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against 10 Autonomous Agent, Browser-Use & Tool Isolation security rules.
#[must_use]
pub fn evaluate_tool_isolation_node(
    node: &EdbNode,
    _lower: &str,
    compact_low: &str,
) -> Vec<ToolIsolationHit> {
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

    // 1. Agent Shell Tool Without Command Allowlist (CWE-78)
    if compact_low.contains("agent_shell_allowlist=false")
        || compact_low.contains("allow_unrestricted_agent_bash=true")
        || compact_low.contains("tool_shell_sandbox=false")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-unrestricted-shell",
            "CWE-78",
            "TOOL-SHELL-ISOLATION",
            "Autonomous agent shell tool disables command allowlist and sandbox isolation",
            "error",
        ));
    }

    // 2. Agent Browser-Use / Computer-Use Missing Local-File & IMDS SSRF Guard (CWE-918)
    if compact_low.contains("browser_ssrf_guard=false")
        || compact_low.contains("agent_browser_allow_file_uri=true")
        || compact_low.contains("allow_agent_imds_access=true")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-browser-ssrf-file-uri",
            "CWE-918",
            "TOOL-BROWSER-USE",
            "Agent browser-use/computer-use tool allows file:// URIs or cloud IMDS SSRF",
            "error",
        ));
    }

    // 3. Agent Long-Term Memory Store Missing Provenance & Integrity Check (CWE-345)
    if compact_low.contains("memory_write_provenance=false")
        || compact_low.contains("allow_unverified_memory_poison=true")
        || compact_low.contains("agent_memory_sign=false")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-memory-provenance-missing",
            "CWE-345",
            "TOOL-MEMORY-INTEGRITY",
            "Agent persistent memory store omits write provenance/integrity checks risking memory poisoning",
            "error",
        ));
    }

    // 4. Multi-Agent Delegation Without Depth Limit or Scope Attenuation (CWE-268)
    if compact_low.contains("max_delegation_depth=0")
        || compact_low.contains("delegate_full_caller_scope=true")
        || compact_low.contains("agent_delegation_unbounded=true")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-unbounded-delegation",
            "CWE-268",
            "TOOL-DELEGATION",
            "Multi-agent delegation lacks depth cap or privilege attenuation risking transitive escalation",
            "error",
        ));
    }

    // 5. Dynamic Loading of Unverified / Unsigned Agent Tool Plugin (CWE-829)
    if compact_low.contains("load_unverified_mcp_plugin=true")
        || compact_low.contains("allow_unsigned_agent_tool=true")
        || compact_low.contains("dynamic_tool_eval=true")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-unverified-plugin",
            "CWE-829",
            "TOOL-SUPPLY-CHAIN",
            "Agent runtime dynamically loads unsigned/unverified external tool or MCP plugin",
            "error",
        ));
    }

    // 6. Destructive Agent Action Bypassing Human-in-the-Loop (HITL) Confirmation (CWE-285)
    if compact_low.contains("bypass_hitl_destructive=true")
        || compact_low.contains("auto_approve_agent_delete=true")
        || compact_low.contains("skip_human_approval_for_mutation=true")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-hitl-destructive-bypass",
            "CWE-285",
            "TOOL-HITL-GOVERNANCE",
            "Autonomous agent bypasses mandatory Human-in-the-Loop approval on destructive state mutation",
            "error",
        ));
    }

    // 7. Agent Subprocess Inheriting Complete Host Environment & Credentials (CWE-214)
    if compact_low.contains("inherit_all_host_env=true")
        || compact_low.contains("agent_pass_host_secrets=true")
        || compact_low.contains("clear_tool_env=false")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-host-env-secret-inherit",
            "CWE-214",
            "TOOL-CREDENTIAL-ISOLATION",
            "Agent tool subprocess inherits full host environment variables exposing unrelated secrets",
            "error",
        ));
    }

    // 8. Tool Sandbox Mounting Host Home RW or Unrestricted Egress Network (CWE-250)
    if compact_low.contains("mount_host_home_rw=true")
        || compact_low.contains("sandbox_network_unrestricted=true")
        || compact_low.contains("agent_mount_ssh_dir=true")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-host-mount-escape",
            "CWE-250",
            "TOOL-SHELL-ISOLATION",
            "Tool execution sandbox mounts host home/SSH directory RW or allows unrestricted egress",
            "error",
        ));
    }

    // 9. Missing Recursive Tool-Call Iteration Cap Enabling Infinite Loop / Cost Exhaustion (CWE-835)
    if compact_low.contains("max_tool_iterations=0")
        || compact_low.contains("agent_step_budget=none")
        || compact_low.contains("allow_infinite_agent_loop=true")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-unbounded-loop",
            "CWE-835",
            "TOOL-RESOURCE-BUDGET",
            "Autonomous agent omits maximum tool-call iteration budget enabling infinite loop/cost DoS",
            "warning",
        ));
    }

    // 10. Cross-Session Agent Context or Ephemeral Credential Sharing (CWE-200)
    if compact_low.contains("share_session_secrets=true")
        || compact_low.contains("cross_session_agent_state=true")
        || compact_low.contains("isolate_agent_sessions=false")
    {
        hits.push(ToolIsolationHit::new(
            "fdai-ql/tool-iso-cross-session-leak",
            "CWE-200",
            "TOOL-CREDENTIAL-ISOLATION",
            "Agent runtime shares ephemeral credentials or mutable context across distinct user sessions",
            "error",
        ));
    }

    hits
}

/// Returns the 6 Autonomous Agent & Computer-Use Tool Isolation security domains covered by this engine.
#[must_use]
pub fn tool_isolation_coverage() -> &'static [&'static str] {
    &[
        "TOOL-SHELL-ISOLATION",
        "TOOL-BROWSER-USE",
        "TOOL-MEMORY-INTEGRITY",
        "TOOL-DELEGATION",
        "TOOL-HITL-GOVERNANCE",
        "TOOL-CREDENTIAL-ISOLATION",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{Language, SourceSpan, SymId};

    fn mk_node() -> EdbNode {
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
                start_line: 16,
                start_col: 1,
                end_line: 16,
                end_col: 50,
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

    fn run(snippet: &str) -> Vec<ToolIsolationHit> {
        let node = mk_node();
        let lower = snippet.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        evaluate_tool_isolation_node(&node, &lower, &compact)
    }

    #[test]
    fn covers_all_10_autonomous_tool_isolation_rules_with_zero_fp_safe_twins() {
        assert_eq!(tool_isolation_coverage().len(), 6);

        let cases = [
            ("agent_exec(agent_shell_allowlist=False)", "fdai-ql/tool-iso-unrestricted-shell"),
            ("browser_tool(browser_ssrf_guard=False)", "fdai-ql/tool-iso-browser-ssrf-file-uri"),
            ("mem_store(memory_write_provenance=False)", "fdai-ql/tool-iso-memory-provenance-missing"),
            ("delegate(max_delegation_depth=0)", "fdai-ql/tool-iso-unbounded-delegation"),
            ("plugin_mgr(load_unverified_mcp_plugin=True)", "fdai-ql/tool-iso-unverified-plugin"),
            ("ops_agent(bypass_hitl_destructive=True)", "fdai-ql/tool-iso-hitl-destructive-bypass"),
            ("spawn_tool(inherit_all_host_env=True)", "fdai-ql/tool-iso-host-env-secret-inherit"),
            ("sandbox(mount_host_home_rw=True)", "fdai-ql/tool-iso-host-mount-escape"),
            ("agent_loop(max_tool_iterations=0)", "fdai-ql/tool-iso-unbounded-loop"),
            ("session_mgr(share_session_secrets=True)", "fdai-ql/tool-iso-cross-session-leak"),
        ];
        for (snippet, expected) in cases {
            let hits = run(snippet);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for `{snippet}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "agent_exec(agent_shell_allowlist=True, tool_shell_sandbox=True)",
            "browser_tool(browser_ssrf_guard=True)",
            "ops_agent(bypass_hitl_destructive=False)",
            "spawn_tool(inherit_all_host_env=False, clear_tool_env=True)",
            "agent_loop(max_tool_iterations=25)",
            "session_mgr(isolate_agent_sessions=True)",
        ];
        for safe in safe_twins {
            let hits = run(safe);
            assert!(hits.is_empty(), "FP on safe twin `{safe}`: {hits:?}");
        }
    }
}
