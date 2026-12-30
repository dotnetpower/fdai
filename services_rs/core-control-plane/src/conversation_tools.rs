// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::collections::BTreeMap;
pub const MAX_TRACE_REF_CHARS: i64 = 256;
pub const MAX_OUTPUT_BYTES: i64 = 65536;
pub const MAX_EVIDENCE_REFS: i64 = 20;
pub const MAX_IN_FLIGHT: i64 = 16;

#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgentToolStatus {
    #[default]
    Ok,
    Abstain,
}

impl AgentToolStatus {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Abstain => "abstain",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentToolResult {
    pub agent: String,
    pub tool_id: String,
    pub status: AgentToolStatus,
    pub answer: Option<String>,
    pub facts: BTreeMap<String, String>,
    pub evidence_refs: Vec<String>,
    pub reason: Option<String>,
    pub trace_ref: String,
    pub charter_version: String,
    pub charter_sha256: String,
    pub prompt_sha256: String,
    pub allowed_tools: Vec<String>,
    pub evidence_ref_count: i64,
    pub evidence_refs_truncated: bool,
    pub sensitivity_labels: Vec<String>,
}

pub const TOOL_ANALYZE_VULN_CAUSALITY: &str = "analyze_code_cloud_vuln_causality";
/// Why [`TOOL_ANALYZE_VULN_CAUSALITY`] gives no answer.
pub const REASON_NO_FINDINGS_SOURCE: &str = "observed_code_security_findings_not_available";
pub const SHUTDOWN_TIMEOUT_SECONDS: f64 = 1.0;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentConversationToolRegistry {
    pub initialized: bool,
}

impl AgentConversationToolRegistry {
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub async fn invoke(&self, mut agent_name: String, mut tool_id: String, mut question: String, mut trace_ref: String) -> AgentToolResult {
        if tool_id == TOOL_ANALYZE_VULN_CAUSALITY {
            if question.trim().is_empty() {
                return self.abstain(
                    agent_name,
                    tool_id,
                    String::from("empty_vulnerability_query_fail_closed"),
                    trace_ref,
                );
            }
            // The tool has no source of scan findings. Analyzing the words of the question instead would
            // report clusters, proofs and a confidence for a finding that nobody observed.
            return self.abstain(
                agent_name,
                tool_id,
                String::from(REASON_NO_FINDINGS_SOURCE),
                trace_ref,
            );
        }
        AgentToolResult { agent: agent_name.clone(), tool_id: tool_id.clone(), reason: None, ..Default::default() }
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn snapshot(&self) -> std::collections::BTreeMap<String, String> {
        std::collections::BTreeMap::from([
            (String::from("registered"), String::from("1")),
            (String::from("available"), String::new()),
            (String::from("disabled"), String::from(TOOL_ANALYZE_VULN_CAUSALITY)),
            (String::from("in_flight"), String::from("0")),
            (String::from("in_flight_limit"), MAX_IN_FLIGHT.to_string()),
            (String::from("stopped"), String::from("false")),
            (String::from("by_agent"), String::from("Heimdall,Odin,Vidar,Forseti,Bragi")),
        ])
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub async fn stop(&mut self) {
        if !self.initialized {
            return;
        }
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub async fn invoke_agent(mut agent: String, mut tool_id: String, mut question: String, mut trace_ref: String) -> std::collections::BTreeMap<String, String> {
        std::collections::BTreeMap::new()
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    pub fn task_done(&self, mut task: String) {
        if !self.initialized {
            return;
        }
    }
    #[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
    #[must_use]
    pub fn abstain(&self, mut agent_name: String, mut tool_id: String, mut reason: String, mut trace_ref: String) -> AgentToolResult {
        AgentToolResult {
            agent: agent_name.clone(),
            tool_id: tool_id.clone(),
            status: AgentToolStatus::Abstain,
            answer: None,
            reason: Some(reason.clone()),
            trace_ref: trace_ref.clone(),
            ..Default::default()
        }
    }
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn is_finite_number(mut value: String) -> bool {
    if (!(true)) || (false) {
        return false;
    }
    false
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn policy_attribution(mut agent: String) -> (String, String, String) {
    (String::new(), String::new(), String::new())
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
#[allow(clippy::type_complexity)]
pub fn evidence_refs(mut facts: std::collections::BTreeMap<String, String>, mut agent_name: String) -> (Vec<String>, i64) {
    (Vec::new(), 0_i64)
}

pub const PUBLIC_EXPORTS: &[&str] = &["AgentConversationToolRegistry", "AgentToolResult", "AgentToolStatus", "TOOL_ANALYZE_VULN_CAUSALITY"];

#[cfg(test)]
mod vuln_tool_tests {
    use super::*;

    #[tokio::test]
    async fn vuln_causality_tool_abstains_without_observed_findings() {
        let reg = AgentConversationToolRegistry { initialized: true };
        let empty = reg
            .invoke(
                String::from("Bragi"),
                String::from(TOOL_ANALYZE_VULN_CAUSALITY),
                String::from("   "),
                String::from("tr-empty"),
            )
            .await;
        assert_eq!(empty.status, AgentToolStatus::Abstain);

        let res = reg
            .invoke(
                String::from("Odin"),
                String::from(TOOL_ANALYZE_VULN_CAUSALITY),
                String::from("kernel_double_free_memcpy in ike.c"),
                String::from("tr-live-1"),
            )
            .await;
        assert_eq!(res.status, AgentToolStatus::Abstain);
        assert_eq!(res.reason.as_deref(), Some(REASON_NO_FINDINGS_SOURCE));
        assert_eq!(res.answer, None);
        assert!(res.facts.is_empty() && res.evidence_refs.is_empty());
        assert_eq!(reg.snapshot().get("available").map(String::as_str), Some(""));
    }
}
