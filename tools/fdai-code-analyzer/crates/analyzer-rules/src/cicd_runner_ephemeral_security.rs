// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! OWASP CI/CD Security Top 10 & Ephemeral Runner Security Module (`cicd_runner_ephemeral_security`).
//! Zero-CVE Pure-Rust, `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`, zero unwrap/expect/panic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{EdbNode, NodeKind};

/// A single OWASP CI/CD Top 10 or Ephemeral Runner finding emitted by `cicd_runner_ephemeral_security`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CicdRunnerHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub cicd_category: String,
    pub title: String,
    pub severity: String,
}

impl CicdRunnerHit {
    fn new(
        rule_id: &str,
        cwe_id: &str,
        cicd_category: &str,
        title: &str,
        severity: &str,
    ) -> Self {
        Self {
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            cicd_category: cicd_category.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
        }
    }
}

/// Evaluates an EDB node against all 10 OWASP CI/CD Security Top 10 (CICD-SEC-1..10) rules.
#[must_use]
pub fn evaluate_cicd_runner_node(
    node: &EdbNode,
    lower: &str,
    compact_low: &str,
) -> Vec<CicdRunnerHit> {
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

    // 1. CICD-SEC-1: Self-Hosted Runner Triggered by Untrusted pull_request_target (CWE-284)
    if (lower.contains("pull_request_target") && lower.contains("self-hosted"))
        || compact_low.contains("self_hosted_pr_target=true")
        || compact_low.contains("allow_fork_self_hosted=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-self-hosted-pr-target",
            "CWE-284",
            "CICD-SEC-1",
            "Untrusted pull_request_target executes on privileged self-hosted runner (CICD-SEC-1)",
            "error",
        ));
    }

    // 2. CICD-SEC-2: OIDC id-token:write Without Strict Audience/Subject Pinning (CWE-269)
    if compact_low.contains("oidc_audience=\"*\"")
        || compact_low.contains("oidc_audience='*'")
        || compact_low.contains("oidc_subject_wildcard=true")
        || compact_low.contains("id_token_unbounded=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-oidc-unbounded-audience",
            "CWE-269",
            "CICD-SEC-2",
            "CI/CD OIDC identity token configured with wildcard audience or unpinned subject (CICD-SEC-2)",
            "error",
        ));
    }

    // 3. CICD-SEC-3: Shared CI Cache Poisoning Across Untrusted Branches (CWE-494)
    if compact_low.contains("ci_cache_shared_branches=true")
        || compact_low.contains("restore_keys_unbounded=true")
        || compact_low.contains("cache_write_from_fork=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-cache-poisoning-shared-key",
            "CWE-494",
            "CICD-SEC-3",
            "CI build cache key allows fork/untrusted branch write poisoning protected builds (CICD-SEC-3)",
            "error",
        ));
    }

    // 4. CICD-SEC-4: GITHUB_ENV / GITHUB_PATH Untrusted Expression Injection (CWE-78)
    if ((lower.contains(">> $github_env")
        || lower.contains(">> \"$github_env\"")
        || lower.contains(">> $github_path")
        || lower.contains(">> \"$github_path\""))
        && (lower.contains("github.event.") || lower.contains("github.head_ref")))
        || compact_low.contains("github_env_untrusted_write=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-github-env-injection",
            "CWE-78",
            "CICD-SEC-4",
            "Untrusted PR metadata written directly to GITHUB_ENV or GITHUB_PATH enabling RCE (CICD-SEC-4)",
            "error",
        ));
    }

    // 5. CICD-SEC-5: Docker-in-Docker Privileged Mode or docker.sock Mounted in CI Runner (CWE-250)
    if lower.contains("docker:dind") && lower.contains("privileged: true")
        || compact_low.contains("ci_mount_docker_sock=true")
        || (lower.contains("/var/run/docker.sock") && lower.contains("runner"))
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-dind-docker-sock-mount",
            "CWE-250",
            "CICD-SEC-5",
            "CI runner mounts host docker.sock or runs privileged Docker-in-Docker (CICD-SEC-5)",
            "error",
        ));
    }

    // 6. CICD-SEC-6: CI Secret Printed/Echoed Unmasked to Build Logs (CWE-532)
    if (lower.contains("echo ") && lower.contains("${{ secrets."))
        || compact_low.contains("print_ci_secrets=true")
        || compact_low.contains("disable_secret_masking=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-secret-stdout-echo",
            "CWE-532",
            "CICD-SEC-6",
            "CI/CD secret echoed directly to build logs or secret masking disabled (CICD-SEC-6)",
            "error",
        ));
    }

    // 7. CICD-SEC-7: actions/checkout Persisting Credentials on Untrusted Steps (CWE-522)
    if compact_low.contains("persist-credentials:true")
        || compact_low.contains("persist_credentials=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-checkout-persist-creds",
            "CWE-522",
            "CICD-SEC-7",
            "actions/checkout persists git credentials into workspace .git/config (CICD-SEC-7)",
            "warning",
        ));
    }

    // 8. CICD-SEC-8: Unpinned Mutable Reusable / Composite Workflow Reference (@main/@master) (CWE-829)
    if (lower.contains("uses:") && lower.contains(".github/workflows/")
        && (lower.ends_with("@main") || lower.ends_with("@master") || lower.contains("@main ") || lower.contains("@master ")))
        || compact_low.contains("reusable_workflow_unpinned=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-unpinned-reusable-workflow",
            "CWE-829",
            "CICD-SEC-8",
            "Reusable CI workflow pinned to mutable branch ref instead of immutable commit SHA (CICD-SEC-8)",
            "error",
        ));
    }

    // 9. CICD-SEC-9: workflow_run Downloading and Executing Untrusted PR Artifact (CWE-494)
    if (lower.contains("workflow_run") && lower.contains("download-artifact"))
        || compact_low.contains("workflow_run_exec_pr_artifact=true")
        || compact_low.contains("untrusted_artifact_eval=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-workflow-run-artifact-hijack",
            "CWE-494",
            "CICD-SEC-9",
            "Privileged workflow_run downloads and executes untrusted PR artifact (CICD-SEC-9)",
            "error",
        ));
    }

    // 10. CICD-SEC-10: Unsigned / Unverified CI Release Artifact Deployment (CWE-345)
    if compact_low.contains("deploy_unsigned_artifact=true")
        || compact_low.contains("skip_ci_provenance_check=true")
        || compact_low.contains("ci_audit_log_disabled=true")
    {
        hits.push(CicdRunnerHit::new(
            "fdai-ql/cicd-unsigned-artifact-deploy",
            "CWE-345",
            "CICD-SEC-10",
            "CI/CD deployment skips artifact signature/provenance verification or audit logging (CICD-SEC-10)",
            "error",
        ));
    }

    hits
}

/// Returns all 10 OWASP CI/CD Security Top 10 categories covered by this engine.
#[must_use]
pub fn owasp_cicd_top10_coverage() -> &'static [&'static str] {
    &[
        "CICD-SEC-1",
        "CICD-SEC-2",
        "CICD-SEC-3",
        "CICD-SEC-4",
        "CICD-SEC-5",
        "CICD-SEC-6",
        "CICD-SEC-7",
        "CICD-SEC-8",
        "CICD-SEC-9",
        "CICD-SEC-10",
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
                start_line: 15,
                start_col: 1,
                end_line: 15,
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

    fn run(snippet: &str) -> Vec<CicdRunnerHit> {
        let node = mk_node(NodeKind::WorkflowStep);
        let lower = snippet.to_ascii_lowercase();
        let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
        evaluate_cicd_runner_node(&node, &lower, &compact)
    }

    #[test]
    fn covers_all_10_owasp_cicd_top10_rules_with_zero_fp_safe_twins() {
        assert_eq!(owasp_cicd_top10_coverage().len(), 10);

        let cases = [
            ("on: pull_request_target runs-on: self-hosted", "fdai-ql/cicd-self-hosted-pr-target"),
            ("oidc_audience='*'", "fdai-ql/cicd-oidc-unbounded-audience"),
            ("cache_write_from_fork=true", "fdai-ql/cicd-cache-poisoning-shared-key"),
            ("echo \"TITLE=${{ github.event.pull_request.title }}\" >> $GITHUB_ENV", "fdai-ql/cicd-github-env-injection"),
            ("image: docker:dind privileged: true", "fdai-ql/cicd-dind-docker-sock-mount"),
            ("echo ${{ secrets.DEPLOY_TOKEN }}", "fdai-ql/cicd-secret-stdout-echo"),
            ("persist-credentials: true", "fdai-ql/cicd-checkout-persist-creds"),
            ("uses: org/repo/.github/workflows/release.yml@main", "fdai-ql/cicd-unpinned-reusable-workflow"),
            ("on: workflow_run uses: actions/download-artifact", "fdai-ql/cicd-workflow-run-artifact-hijack"),
            ("deploy_unsigned_artifact=true", "fdai-ql/cicd-unsigned-artifact-deploy"),
        ];
        for (snippet, expected) in cases {
            let hits = run(snippet);
            assert!(
                hits.iter().any(|h| h.rule_id == expected),
                "expected {expected} for `{snippet}`, got {hits:?}"
            );
        }

        let safe_twins = [
            "on: pull_request runs-on: ubuntu-latest",
            "persist-credentials: false",
            "uses: org/repo/.github/workflows/release.yml@0123456789abcdef0123456789abcdef01234567",
            "deploy_unsigned_artifact=false",
            "oidc_audience='https://sts.amazonaws.com'",
        ];
        for safe in safe_twins {
            let hits = run(safe);
            assert!(hits.is_empty(), "FP on safe twin `{safe}`: {hits:?}");
        }
    }
}
