use fdai_xtask::issue_ops::{
    issue_fingerprint, label_for_hostname, select_next_issues, Issue,
};
use fdai_xtask::ops::{
    resolve_affected_crates, restore_source_mtimes, AffectedScope, WorkspaceCrateInfo,
};
use fdai_xtask::repo_ops::{
    compute_next_version, evaluate_pre_tool_dispatch, run_validate_cross_path_safeguard_evidence,
    select_stale_broker_groups, terminal_requires_policy,
};
use ring::digest::{digest, SHA256};
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

fn sha256_hex(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut out = String::with_capacity(d.as_ref().len() * 2);
    for b in d.as_ref() {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn sample_graph() -> Vec<WorkspaceCrateInfo> {
    vec![
        WorkspaceCrateInfo {
            name: String::from("fdai-contracts"),
            rel_dir: String::from("crates/contracts/fdai-contracts"),
            internal_deps: vec![],
        },
        WorkspaceCrateInfo {
            name: String::from("fdai-domain-core"),
            rel_dir: String::from("crates/core/fdai-domain-core"),
            internal_deps: vec![String::from("fdai-contracts")],
        },
        WorkspaceCrateInfo {
            name: String::from("fdai-hub"),
            rel_dir: String::from("lifecycle_rs/hub"),
            internal_deps: vec![String::from("fdai-domain-core")],
        },
        WorkspaceCrateInfo {
            name: String::from("fdai-console-v4"),
            rel_dir: String::from("console_rs"),
            internal_deps: vec![String::from("fdai-domain-core")],
        },
    ]
}

#[test]
fn affected_crates_resolves_leaf_transitive_tests_only_global_and_docs_only() {
    let graph = sample_graph();

    // Leaf crate change isolates only that crate (does not pull in console_rs).
    assert_eq!(
        resolve_affected_crates(&graph, &[String::from("lifecycle_rs/hub/src/main.rs")]),
        AffectedScope::Crates(vec![String::from("fdai-hub")])
    );

    // Integration-test-only change inside a shared hub crate MUST isolate only that crate
    // without triggering transitive reverse dependents.
    assert_eq!(
        resolve_affected_crates(
            &graph,
            &[String::from("crates/contracts/fdai-contracts/tests/integration.rs")]
        ),
        AffectedScope::Crates(vec![String::from("fdai-contracts")])
    );

    // Mixed tests/ + src/ change on a shared crate still propagates transitively.
    assert_eq!(
        resolve_affected_crates(
            &graph,
            &[
                String::from("crates/contracts/fdai-contracts/tests/integration.rs"),
                String::from("crates/contracts/fdai-contracts/src/lib.rs"),
            ]
        ),
        AffectedScope::Crates(vec![
            String::from("fdai-console-v4"),
            String::from("fdai-contracts"),
            String::from("fdai-domain-core"),
            String::from("fdai-hub"),
        ])
    );

    // Global build/contract files escalate safely to full workspace.
    assert_eq!(
        resolve_affected_crates(&graph, &[String::from("Cargo.lock")]),
        AffectedScope::All
    );
    assert_eq!(
        resolve_affected_crates(&graph, &[String::from(".github/workflows/ci.yml")]),
        AffectedScope::All
    );
    assert_eq!(
        resolve_affected_crates(&graph, &[String::from("migrations/0260_new.sql")]),
        AffectedScope::All
    );

    // Docs or excluded external paths require no workspace unit-test reruns.
    assert_eq!(
        resolve_affected_crates(
            &graph,
            &[
                String::from("docs/user-guide/quickstart.md"),
                String::from("tools/fdai-code-analyzer/crates/analyzer-rules/src/lib.rs"),
            ]
        ),
        AffectedScope::None
    );
}

#[test]
fn restore_source_mtimes_restores_unchanged_and_preserves_modified_files() {
    let base = std::env::temp_dir().join(format!(
        "fdai-xtask-mtime-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    assert!(fs::create_dir_all(&base).is_ok());
    let unchanged = base.join("unchanged.rs");
    let modified = base.join("modified.rs");
    let manifest = base.join("mtimes.tsv");
    assert!(fs::write(&unchanged, "fn a() {}\n").is_ok());
    assert!(fs::write(&modified, "fn b() {}\n").is_ok());

    let old_secs = 1_700_000_000_u64;
    let unchanged_sha = sha256_hex(b"fn a() {}\n");
    let modified_sha = sha256_hex(b"fn b() {}\n");
    let manifest_body = format!(
        "{old_secs}\t0\t{unchanged_sha}\tunchanged.rs\n{old_secs}\t0\t{modified_sha}\tmodified.rs\n"
    );
    assert!(fs::write(&manifest, manifest_body).is_ok());

    // Mutate modified.rs so its digest diverges and must keep its newer mtime.
    assert!(fs::write(&modified, "fn b() { let _ = 1; }\n").is_ok());

    let res = restore_source_mtimes(&base, &manifest);
    assert_eq!(res, Ok((1, 1)));

    let unchanged_secs = fs::metadata(&unchanged)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    let modified_secs = fs::metadata(&modified)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    assert_eq!(unchanged_secs, Some(old_secs));
    assert!(modified_secs.is_some_and(|s| s > old_secs));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn normalizes_hostname_label_and_selects_unreviewed_issues() {
    assert_eq!(
        label_for_hostname("My_Dev--Box.01"),
        Ok(String::from("inprogress:my_dev-box.01"))
    );
    assert!(label_for_hostname("...").is_err());

    let i1 = Issue {
        number: 1,
        title: String::from("Alpha"),
        created_at: String::from("2026-01-01T00:00:00Z"),
        updated_at: String::from("2026-01-01T00:00:00Z"),
        state: String::from("OPEN"),
        labels: vec![String::from("bug")],
        url: String::from("https://example.invalid/1"),
        body: String::from("body"),
    };
    let i2 = Issue {
        number: 2,
        title: String::from("Beta"),
        created_at: String::from("2026-01-02T00:00:00Z"),
        updated_at: String::from("2026-01-02T00:00:00Z"),
        state: String::from("OPEN"),
        labels: Vec::new(),
        url: String::from("https://example.invalid/2"),
        body: String::from("body2"),
    };
    let mut latest = BTreeMap::new();
    latest.insert(
        1,
        json!({
            "event": "reviewed",
            "issue_number": 1,
            "issue_fingerprint": issue_fingerprint(&i1),
        }),
    );
    let picked = select_next_issues(&[i2.clone(), i1], &latest, 5);
    assert_eq!(picked, Ok(vec![i2]));
}

#[test]
fn next_version_computes_semver_patch_increment() {
    assert_eq!(
        compute_next_version(["foo", "v1.2.3", "v1.2.10", "v0.9.99"]),
        "1.2.11"
    );
    assert_eq!(compute_next_version(["non-semver"]), "0.1.1");
    assert_eq!(compute_next_version(std::iter::empty::<&str>()), "0.1.1");
}

#[test]
fn pre_tool_dispatch_filters_safe_vs_policy_commands() {
    assert!(terminal_requires_policy("git status"));
    assert!(terminal_requires_policy("terraform plan"));
    assert!(!terminal_requires_policy("gh run list --limit 5"));
    assert!(!terminal_requires_policy("cargo test -p fdai-xtask"));

    let safe_read = json!({"tool_name": "read_file", "tool_input": {"filePath": "src/lib.rs"}});
    assert_eq!(evaluate_pre_tool_dispatch(&safe_read)["continue"], json!(true));

    let heavy = json!({"tool_name": "run_in_terminal", "tool_input": {"command": "bash scripts/verify.sh --all"}});
    assert!(evaluate_pre_tool_dispatch(&heavy).get("systemMessage").is_some());
}

#[test]
fn safeguard_contract_validates_workspace_file() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let res = run_validate_cross_path_safeguard_evidence(&root, None);
    assert!(res.is_ok(), "unexpected failure: {res:?}");
}

#[test]
fn broker_group_selector_identifies_only_empty_dead_pid_groups() {
    let listing = "BROKER GROUP STATE\n0 fdai-agent-introspection-server.local-1234.abcdef012345 Empty\n0 fdai-agent-introspection-server.local-5678.abcdef012345 Empty\n0 fdai-agent-introspection-server.local-9999.abcdef012345 Stable\n0 unrelated-group Empty\n";
    let res = select_stale_broker_groups(listing, |pid| pid == 5678);
    assert_eq!(
        res,
        Ok(vec![String::from(
            "fdai-agent-introspection-server.local-1234.abcdef012345"
        )])
    );
}
