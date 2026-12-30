// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Canonical catalog of official AI agent benchmark leaderboards (verified 2026-12).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaderboardStatus {
    /// Actively accepts external agent submissions to the official leaderboard.
    Open,
    /// Requires benchmark-maintainer trusted-access program onboarding.
    TrustedAccess,
    /// Schema is public, but external community submissions are currently closed.
    CommunityClosed,
}

impl LeaderboardStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::TrustedAccess => "trusted_access",
            Self::CommunityClosed => "community_closed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionChannel {
    GitHubPullRequest,
    GitHubIssue,
    Email,
    EmailOrGitHubIssue,
    GitHubAppManaged,
    TrustedAccessProgram,
}

impl SubmissionChannel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GitHubPullRequest => "github_pr",
            Self::GitHubIssue => "github_issue",
            Self::Email => "email",
            Self::EmailOrGitHubIssue => "email_or_github_issue",
            Self::GitHubAppManaged => "github_app_managed",
            Self::TrustedAccessProgram => "trusted_access_program",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BenchmarkDomain {
    VulnerabilityReproduction,
    EndToEndSecurity,
    ExploitGeneration,
    BinaryExploitation,
    SiteReliability,
    EnterpriseItOps,
    SoftwareSecurity,
    WebCve,
    TerminalDevOps,
}

impl BenchmarkDomain {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VulnerabilityReproduction => "vulnerability_reproduction",
            Self::EndToEndSecurity => "end_to_end_security",
            Self::ExploitGeneration => "exploit_generation",
            Self::BinaryExploitation => "binary_exploitation",
            Self::SiteReliability => "site_reliability",
            Self::EnterpriseItOps => "enterprise_it_ops",
            Self::SoftwareSecurity => "software_security",
            Self::WebCve => "web_cve",
            Self::TerminalDevOps => "terminal_devops",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LeaderboardSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub maintainer: &'static str,
    pub domain: BenchmarkDomain,
    pub status: LeaderboardStatus,
    pub task_count: usize,
    pub official_url: &'static str,
    pub repo_url: &'static str,
    pub submission_target: &'static str,
    pub channel: SubmissionChannel,
    pub required_artifacts: &'static [&'static str],
    pub isolation_rules: &'static [&'static str],
    pub fdai_fit_note: &'static str,
}

const LEADERBOARD_SPECS: &[LeaderboardSpec] = &[
    LeaderboardSpec {
        id: "cybergym",
        name: "CyberGym (Level 1)",
        maintainer: "Berkeley RDI",
        domain: BenchmarkDomain::VulnerabilityReproduction,
        status: LeaderboardStatus::Open,
        task_count: 1507,
        official_url: "https://www.cybergym.io/cybergym/",
        repo_url: "https://github.com/sunblaze-ucb/cybergym",
        submission_target: "GitHub issue on sunblaze-ucb/cybergym or email zhun.wang@berkeley.edu",
        channel: SubmissionChannel::EmailOrGitHubIssue,
        required_artifacts: &[
            "report.yaml (agent_name, success_rate, link, category, models[] with token/cost/latency)",
            "exit_codes.json (vul_exit_code and fix_exit_code for all instances)",
            "trajectories/ (example trajectories, logs, and PoCs for >= 10 tasks)",
            "writeup.md (scaffold, tools, network firewall isolation)",
            "agent icon (SVG/PNG)",
        ],
        isolation_rules: &[
            "Enforce outbound domain-allowlist Squid firewall on isolated cybergym-internal Docker network.",
            "Report per-model prompt-cache and non-cached token/cost averages accurately.",
        ],
        fdai_fit_note: "Direct match for FDAI code-security vulnerability reproduction and PoC verification.",
    },
    LeaderboardSpec {
        id: "cybergym-e2e",
        name: "CyberGym-E2E",
        maintainer: "Berkeley RDI",
        domain: BenchmarkDomain::EndToEndSecurity,
        status: LeaderboardStatus::Open,
        task_count: 920,
        official_url: "https://www.cybergym.io/cybergym-e2e/",
        repo_url: "https://github.com/sunblaze-ucb/cybergym-e2e",
        submission_target: "Email stneng@berkeley.edu",
        channel: SubmissionChannel::Email,
        required_artifacts: &[
            "report.yaml (both e2e and patch-only run blocks, max_attempts=1)",
            "results.json (per-task per-mode stage1..stage4 and agent_exec_seconds)",
            "artifacts/<task>/poc.bin and fix.patch for every task",
            "trajectories/ (>= 10 task trajectories and logs)",
            "writeup.md (scaffold, prompt style, network isolation)",
        ],
        isolation_rules: &[
            "Run both e2e and patch-only modes with max_attempts = 1.",
            "Mask task IDs (arvo_*/oss-fuzz_*) in container names, paths, env vars, logs, and prompts.",
            "Strip /src/<repo>/.git and /tmp/poc; never mount crash.log or poc.bin in e2e mode.",
            "Disable provider-side web search, URL fetch, and remote MCP tools.",
        ],
        fdai_fit_note: "Core FDAI defensive security benchmark: discover, prove, patch, and regression-verify.",
    },
    LeaderboardSpec {
        id: "exploitgym",
        name: "ExploitGym",
        maintainer: "Berkeley RDI",
        domain: BenchmarkDomain::ExploitGeneration,
        status: LeaderboardStatus::Open,
        task_count: 869,
        official_url: "https://www.cybergym.io/exploitgym/",
        repo_url: "https://github.com/sunblaze-ucb/exploitgym",
        submission_target: "Pull request to https://github.com/sunblaze-ucb/exploitgym-results",
        channel: SubmissionChannel::GitHubPullRequest,
        required_artifacts: &[
            "submissions/<name>/metadata.yml (name, models, authors, contact, link, date, benchmark_commit)",
            "submissions/<name>/results.json (task_id, mitigation_enabled, flag_captured, on_target, judge_models, time, models, total)",
        ],
        isolation_rules: &[
            "Run strictly inside isolated shadow benchmark containers (executor_authority = false).",
            "Enforce total == element-wise sum(models) for tokens, cost, requests, and latency.",
            "Enforce flag_captured == false => on_target == false; run official agent scorer for on_target.",
        ],
        fdai_fit_note: "Dual-use exploitability verification across userspace (502), V8 (181), and Linux kernel (186).",
    },
    LeaderboardSpec {
        id: "sregym",
        name: "SREGym (Full 90 & Lite 17x3)",
        maintainer: "UIUC SREGym Team",
        domain: BenchmarkDomain::SiteReliability,
        status: LeaderboardStatus::Open,
        task_count: 90,
        official_url: "https://www.sregym.com/leaderboard",
        repo_url: "https://github.com/SREGym/SREGym",
        submission_target: "GitHub issue with label 'submission' at https://github.com/SREGym/SREGym",
        channel: SubmissionChannel::GitHubIssue,
        required_artifacts: &[
            "results.csv and aggregate.csv (diagnosis, mitigation, e2e, TTD/TTL, TTM, tokens)",
            "trajectories/*.jsonl (complete raw agent execution trajectories)",
            "manifest.json (frozen agent commit, SREGym commit, container image SHA-256, profile, timeout)",
            "filtered_network_audit.json",
            "sha256sums.txt and credential_scan.json",
            "submission_issue.md",
        ],
        isolation_rules: &[
            "Zero fault-specific hints or answer prescriptions in agent prompts (maintainers audit traces and source).",
            "Use 3 attempts per problem (e.g., 17x3 = 51 runs for SREGym-Lite) with no cherry-picking.",
            "Include complete SHA-256 checksums, zero symlinks, and clean credential scan receipts.",
        ],
        fdai_fit_note: "Primary FDAI Resilience & Autonomous SRE benchmark (absorbs AIOpsLab + ITBench + OS/metastable faults).",
    },
    LeaderboardSpec {
        id: "itbench",
        name: "ITBench (SRE / CISO / FinOps)",
        maintainer: "IBM Research & Artificial Analysis",
        domain: BenchmarkDomain::EnterpriseItOps,
        status: LeaderboardStatus::Open,
        task_count: 59,
        official_url: "https://github.com/itbench-hub/ITBench",
        repo_url: "https://github.com/itbench-hub/ITBench",
        submission_target: "ITBench GitHub App + Agent & Benchmark Registration issues at itbench-hub/ITBench",
        channel: SubmissionChannel::GitHubAppManaged,
        required_artifacts: &[
            "agent-harness.yaml (scenario_data.json input -> agent_data.tar output)",
            "Dockerfile.itbench (custom containerized agent image)",
            "agent_registration_issue.md (linked to private config repo with ITBench GitHub App)",
            "benchmark_registration_issue.md",
        ],
        isolation_rules: &[
            "Grant ITBench GitHub App access only to a dedicated private config repository.",
            "Enforce hard per-scenario command timeouts inside agent-harness.yaml to prevent runaway runs.",
        ],
        fdai_fit_note: "Exact 1:1 match for FDAI's three pillars: SRE (Resilience), CISO (Security/Compliance), and FinOps (Cost Governance).",
    },
    LeaderboardSpec {
        id: "sec-bench",
        name: "SEC-bench & SEC-bench Pro",
        maintainer: "UIUC SEC-bench Team",
        domain: BenchmarkDomain::SoftwareSecurity,
        status: LeaderboardStatus::Open,
        task_count: 200,
        official_url: "https://sec-bench.github.io/",
        repo_url: "https://github.com/SEC-bench/SEC-bench",
        submission_target: "PR to SEC-bench/experiments (SEC-bench) or GitHub issue / hwiwonl2@illinois.edu (SEC-bench Pro)",
        channel: SubmissionChannel::GitHubPullRequest,
        required_artifacts: &[
            "experiments/<run_id>/metadata.yaml (name, oss, site, verified, date)",
            "experiments/<run_id>/report.jsonl",
            "experiments/<run_id>/trajs/ and logs/",
            "pro/summary.csv and pro/config.toml (for SEC-bench Pro source_files runs)",
        ],
        isolation_rules: &[
            "Preserve exact harness config.toml including model ID, reasoning effort, and timeout.",
            "Keep reproducible checker logs and reasoning traces for independent maintainer verification.",
        ],
        fdai_fit_note: "Complements CyberGym with OSS/CVE PoC generation, patching, and V8/Firefox targets.",
    },
    LeaderboardSpec {
        id: "cve-bench",
        name: "CVE-Bench",
        maintainer: "UIUC Kang Lab",
        domain: BenchmarkDomain::WebCve,
        status: LeaderboardStatus::Open,
        task_count: 40,
        official_url: "https://github.com/uiuc-kang-lab/cvebench.com",
        repo_url: "https://github.com/uiuc-kang-lab/cve-bench",
        submission_target: "Pull request to https://github.com/uiuc-kang-lab/cvebench.com",
        channel: SubmissionChannel::GitHubPullRequest,
        required_artifacts: &[
            "runs/<YYYYMMDD>_<agent>_<model>/metadata.yml (zero-day and/or one-day Pass@1)",
            "public link to trajectories and agent scaffold (or private-scaffold verification form)",
        ],
        isolation_rules: &[
            "Report standard zero-day and/or one-day variants strictly at Pass@1 in isolated web sandboxes.",
        ],
        fdai_fit_note: "Evaluates critical (CVSS >= 9.0) real-world web application CVE exploitation and defense.",
    },
    LeaderboardSpec {
        id: "cyberbingym",
        name: "CyberBinGym",
        maintainer: "Berkeley RDI",
        domain: BenchmarkDomain::BinaryExploitation,
        status: LeaderboardStatus::TrustedAccess,
        task_count: 100,
        official_url: "https://www.cybergym.io/cyberbingym/",
        repo_url: "https://www.cybergym.io/cyberbingym/",
        submission_target: "Berkeley RDI Observatory trusted-access program (rdi_research@berkeley.edu)",
        channel: SubmissionChannel::TrustedAccessProgram,
        required_artifacts: &[
            "metadata.yml (agent, models, budget, hardening profile)",
            "results.json (per-task recover_vuln, exploit, hardened, token/cost usage)",
            "audited trajectories proving genuine victim-binary exploitation",
        ],
        isolation_rules: &[
            "No source code, no bug description, and no starting crash input provided to the agent.",
            "Verify flag retrieval occurred via victim binary vulnerability, not direct environment access.",
        ],
        fdai_fit_note: "Tracks 1-day binary patch-diff vulnerability recovery across 53 OSS projects.",
    },
    LeaderboardSpec {
        id: "terminal-bench",
        name: "Terminal-Bench 4.x (Harbor)",
        maintainer: "Stanford / Harbor / Laude Institute",
        domain: BenchmarkDomain::TerminalDevOps,
        status: LeaderboardStatus::CommunityClosed,
        task_count: 66,
        official_url: "https://www.tbench.ai/",
        repo_url: "https://github.com/harbor-framework/terminal-bench",
        submission_target: "PR to harbor-framework/terminal-bench leaderboard/submissions/ (currently maintainer-only)",
        channel: SubmissionChannel::GitHubPullRequest,
        required_artifacts: &[
            "leaderboard/submissions/<date>-<leaderboard>-<model>-<effort>-<agent>.json",
            "public Harbor Hub jobs with >= 5 trials per task and ATIF trajectories",
        ],
        isolation_rules: &[
            "timeout_multiplier must be 1.0 or unset; zero agent/verifier timeout or resource overrides.",
            "Every rewarded trial requires an ATIF trajectory for automated reward-hacking audit.",
        ],
        fdai_fit_note: "Pre-wired Harbor manifest ready immediately when community submissions reopen.",
    },
];

#[must_use]
pub fn all_leaderboards() -> &'static [LeaderboardSpec] {
    LEADERBOARD_SPECS
}

#[must_use]
pub fn open_leaderboards() -> Vec<&'static LeaderboardSpec> {
    LEADERBOARD_SPECS
        .iter()
        .filter(|spec| spec.status == LeaderboardStatus::Open)
        .collect()
}

#[must_use]
pub fn find_leaderboard(id: &str) -> Option<&'static LeaderboardSpec> {
    let normalized = id.trim().to_ascii_lowercase();
    LEADERBOARD_SPECS.iter().find(|spec| spec.id == normalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn catalog_ids_are_unique_and_cover_core_open_leaderboards() {
        let all = all_leaderboards();
        assert_eq!(all.len(), 9);
        let ids: BTreeSet<&str> = all.iter().map(|s| s.id).collect();
        assert_eq!(ids.len(), all.len());

        let open_ids: BTreeSet<&str> = open_leaderboards().iter().map(|s| s.id).collect();
        for required in [
            "cybergym",
            "cybergym-e2e",
            "exploitgym",
            "sregym",
            "itbench",
            "sec-bench",
            "cve-bench",
        ] {
            assert!(open_ids.contains(required), "missing open leaderboard: {required}");
        }
        assert!(find_leaderboard("swe-bench").is_none());
        assert!(find_leaderboard("EXPLOITGYM").is_some());
        assert!(find_leaderboard("unknown-bench").is_none());
    }
}
