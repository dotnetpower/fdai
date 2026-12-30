// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

mod pr_delivery;

fn run_parallel_rust_gates(root: &std::path::Path) -> Result<(usize, usize, usize), String> {
    std::thread::scope(|s| {
        let t_verify = s.spawn(|| fdai_xtask::verify_workspace_zero_python_and_core_isolation(root));
        let t_migs = s.spawn(|| fdai_xtask::ops::check_migrations_integrity(root));
        let t_hygiene = s.spawn(|| fdai_xtask::ops::check_repo_hygiene(root));
        let verified = t_verify
            .join()
            .map_err(|_| String::from("verify thread panicked"))??;
        let migs = t_migs
            .join()
            .map_err(|_| String::from("migrations thread panicked"))??;
        let hygiene = t_hygiene
            .join()
            .map_err(|_| String::from("hygiene thread panicked"))??;
        Ok((verified, migs, hygiene))
    })
}

fn main() {
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let mdir = std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(
        || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        std::path::PathBuf::from,
    );
    let root = if cwd.join("deny.toml").is_file() {
        cwd
    } else {
        mdir.join("../..")
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("verify");

    let res: Result<String, String> = match cmd {
        "pr-delivery-watch" => pr_delivery::run(&root, &args[1..]),
        "verify" => fdai_xtask::verify_workspace_zero_python_and_core_isolation(&root)
            .map(|n| format!("Zero-Python & Hexagonal Core gate PASS ({n} items verified)")),
        "check-migrations" => fdai_xtask::ops::check_migrations_integrity(&root)
            .map(|n| format!("SQL migrations integrity PASS ({n} files verified)")),
        "integrity-manifest" => {
            let check_only = args.iter().any(|a| a == "--check");
            let out_rel = args
                .windows(2)
                .find(|w| w[0] == "--out")
                .map(|w| w[1].as_str());
            let source = args
                .windows(2)
                .find(|w| w[0] == "--source")
                .map(|w| w[1].as_str())
                .unwrap_or("worktree");
            fdai_xtask::ops::run_integrity_manifest(&root, check_only, out_rel, source)
                .map(|n| format!("Integrity manifest OK ({n} framework-surface files hashed, source={source})"))
        }
        "check-hygiene" => fdai_xtask::ops::check_repo_hygiene(&root)
            .map(|n| format!("Pure-Rust hygiene gate PASS ({n} files verified)")),
        "check-doc-links" => fdai_xtask::doc_anchors::check_doc_links(&root)
            .map(|n| format!("Document file links PASS ({n} links verified)")),
        "check-doc-anchors" => fdai_xtask::doc_anchors::check_doc_anchors(&root)
            .map(|n| format!("Document section links PASS ({n} links verified)")),
        "check-doc-paths" => fdai_xtask::doc_paths::check_doc_paths(&root)
            .map(|n| format!("Paths in documents PASS ({n} paths verified)")),
        "check-external-addresses" => fdai_xtask::external_addresses::check_external_addresses(&root)
            .map(|n| format!("External address list PASS ({n} addresses checked)")),
        "check-public-ids" => fdai_xtask::public_ids::check_public_ids(&root)
            .map(|n| format!("Public ids PASS ({n} files verified)")),
        "check-plain-terms" => fdai_xtask::plain_terms::check_plain_terms(&root)
            .map(|n| format!("Plain words PASS ({n} files verified)")),
        "plain-terms" => fdai_xtask::plain_terms::write_plain_terms(&root)
            .map(|n| format!("Wrote plain words into {n} files")),
        "add-license-headers" => fdai_xtask::license_headers::add_license_headers(&root, &args[1..])
            .map(|n| format!("Added the license header to {n} files")),
        "check-license-headers" => if args.iter().any(|a| a == "--new") {
                fdai_xtask::license_headers::check_new_files(&root)
            } else {
                fdai_xtask::license_headers::check_license_headers(&root)
            }
            .map(|n| format!("License headers PASS ({n} files checked)")),
        "check-translations" => fdai_xtask::repo_contracts::check_translations(&root)
            .map(|n| format!("Translations PASS ({n} documents compared)")),
        "refresh-translation-sha" => {
            fdai_xtask::repo_contracts::refresh_translation_sha(&root, &args[1..])
                .map(|n| format!("Recorded the English version in {n} translation(s)"))
        }
        "check-named-paths" => fdai_xtask::repo_contracts::check_named_paths(&root)
            .map(|n| format!("Code owners, design routes, and instructions PASS ({n} paths and files verified)")),
        "pre-commit" => {
            fdai_xtask::ops::check_staged_zero_python(&root).and_then(|staged| {
                fdai_xtask::license_headers::check_new_files(&root)?;
                let (verified, migs, hygiene) = run_parallel_rust_gates(&root)?;
                fdai_xtask::public_ids::check_public_ids(&root)?;
                fdai_xtask::plain_terms::check_plain_terms(&root)?;
                Ok(format!(
                    "Pre-commit Rust gate PASS (staged={staged}, verified={verified}, migrations={migs}, hygiene={hygiene})"
                ))
            })
        }
        "pre-push" => run_parallel_rust_gates(&root).and_then(|(verified, migs, hygiene)| {
            let links = fdai_xtask::doc_anchors::check_doc_links(&root)?;
            let anchors = fdai_xtask::doc_anchors::check_doc_anchors(&root)?;
            fdai_xtask::public_ids::check_public_ids(&root)?;
            fdai_xtask::plain_terms::check_plain_terms(&root)?;
            fdai_xtask::license_headers::check_license_headers(&root)?;
            let addresses = fdai_xtask::external_addresses::check_external_addresses(&root)?;
            let translations = fdai_xtask::repo_contracts::check_translations(&root)?;
            let paths = fdai_xtask::repo_contracts::check_named_paths(&root)?;
            let doc_paths = fdai_xtask::doc_paths::check_doc_paths(&root)?;
            Ok(format!(
                "Pre-push Rust gate PASS (verified={verified}, migrations={migs}, hygiene={hygiene}, file_links={links}, section_links={anchors}, addresses={addresses}, translations={translations}, named_paths={paths}, doc_paths={doc_paths})"
            ))
        }),
        "affected-crates" => {
            let base = args
                .windows(2)
                .find(|w| w[0] == "--base")
                .map_or("HEAD^1", |w| w[1].as_str());
            let head = args
                .windows(2)
                .find(|w| w[0] == "--head")
                .map_or("HEAD", |w| w[1].as_str());
            fdai_xtask::ops::run_affected_crates_range(&root, base, head).map(|scope| match scope {
                fdai_xtask::ops::AffectedScope::All => String::from("ALL"),
                fdai_xtask::ops::AffectedScope::None => String::from("NONE"),
                fdai_xtask::ops::AffectedScope::Crates(list) => list.join("\n"),
            })
        }
        "save-mtimes" => {
            let manifest = args
                .windows(2)
                .find(|w| w[0] == "--manifest")
                .map_or("target/.fdai-source-mtimes.tsv", |w| w[1].as_str());
            let manifest_path = if std::path::Path::new(manifest).is_absolute() {
                std::path::PathBuf::from(manifest)
            } else {
                root.join(manifest)
            };
            fdai_xtask::ops::save_source_mtimes(&root, &manifest_path)
                .map(|n| format!("Saved source mtimes ({n} files -> {})", manifest_path.display()))
        }
        "restore-mtimes" => {
            let manifest = args
                .windows(2)
                .find(|w| w[0] == "--manifest")
                .map_or("target/.fdai-source-mtimes.tsv", |w| w[1].as_str());
            let manifest_path = if std::path::Path::new(manifest).is_absolute() {
                std::path::PathBuf::from(manifest)
            } else {
                root.join(manifest)
            };
            fdai_xtask::ops::restore_source_mtimes(&root, &manifest_path).map(
                |(restored, changed)| {
                    format!(
                        "Restored source mtimes (restored={restored}, changed={changed}, manifest={})",
                        manifest_path.display()
                    )
                },
            )
        }
        "next-version" => fdai_xtask::repo_ops::run_next_version(&root),
        "pre-tool-dispatch" => fdai_xtask::repo_ops::run_pre_tool_dispatch_from_stdin(),
        "validate-cross-path-safeguard-evidence" => {
            let bundle = args
                .windows(2)
                .find(|w| w[0] == "--bundle")
                .map(|w| std::path::PathBuf::from(&w[1]));
            fdai_xtask::repo_ops::run_validate_cross_path_safeguard_evidence(
                &root,
                bundle.as_deref(),
            )
        }
        "local-service-digest" => {
            let paths_only = args.iter().any(|a| a == "--paths-only");
            let mut inputs = Vec::new();
            let mut idx = 1_usize;
            while idx < args.len() {
                let a = &args[idx];
                if a == "--paths-only" {
                    idx += 1;
                } else if a == "--timing-label" {
                    idx += 2;
                } else {
                    inputs.push(a.clone());
                    idx += 1;
                }
            }
            fdai_xtask::repo_ops::run_local_service_digest(&root, paths_only, &inputs)
        }
        "cleanup-local-broker" => {
            let apply = args.iter().any(|a| a == "--apply");
            fdai_xtask::repo_ops::run_cleanup_local_broker(apply)
        }
        "issue-review-ledger" => fdai_xtask::issue_ops::run_issue_review_ledger_cli(&args[1..]),
        "issue-worker-label" => fdai_xtask::issue_ops::run_issue_worker_label_cli(&args[1..]),
        other => Err(format!(
            "unknown fdai-xtask subcommand: {other} (supported: verify, check-migrations, check-hygiene, check-plain-terms, plain-terms, check-doc-links, check-doc-anchors, check-license-headers, add-license-headers, check-translations, refresh-translation-sha, check-named-paths, integrity-manifest, pre-commit, pre-push, affected-crates, save-mtimes, restore-mtimes, next-version, pre-tool-dispatch, validate-cross-path-safeguard-evidence, local-service-digest, cleanup-local-broker, issue-review-ledger, issue-worker-label)"
        )),
    };

    match res {
        Ok(msg) => println!("{msg}"),
        Err(e) => {
            eprintln!("fdai-xtask failed: {e}");
            std::process::exit(1);
        }
    }
}
