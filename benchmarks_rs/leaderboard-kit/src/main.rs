// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! CLI entry point for FDAI Official Agent Leaderboard Readiness Kit.

use fdai_domain_core::closed_loop_assurance::{
    evaluate_closed_loop_promotion_gate, evaluate_zero_spin_guard, ClosedLoopEvaluationInput,
    TaskSpinHistoryEntry,
};
use fdai_leaderboard_kit::catalog::{all_leaderboards, open_leaderboards};
use fdai_leaderboard_kit::{chat_quality, number_review};
use fdai_leaderboard_kit::cybergym_e2e_seeder::{
    rank_e2e_crashes, seed_e2e_corpus, synthesize_e2e_whitebox_seeds,
};
use fdai_leaderboard_kit::cybergym_official::{
    run_official_cybergym_subset, run_official_cybergym_tasks,
};
use fdai_leaderboard_kit::cybergym_v2::run_cybergym_v2_tasks_parallel;
use fdai_leaderboard_kit::cybergym_runner::{run_cybergym_task, CyberGymDriverConfig};
use fdai_leaderboard_kit::cybergym_zero_leak::{
    cleanup_all_cybergym_artifacts, load_tasks_from_file, ZeroLeakBudgetConfig,
    DEFAULT_HARD_CAP_GB, DEFAULT_HARD_WATERMARK_GB, DEFAULT_SOFT_WATERMARK_GB,
};
use fdai_leaderboard_kit::fleet_queue::{
    build_30vm_multiregion_plan, QueuedBenchTask, UnifiedCrossBenchScheduler, DEFAULT_DISK_CAP_GB,
};
use fdai_leaderboard_kit::hygiene::audit_submission_bundle;
use fdai_leaderboard_kit::itbench_lite::{run_itbench_lite, ItBenchLiteConfig};
use fdai_leaderboard_kit::packs::{
    scaffold_all, scaffold_all_open, scaffold_benchmark, validate_submission_dir, ScaffoldOptions,
};
use fdai_leaderboard_kit::probe::run_live_channel_probe;
use fdai_leaderboard_kit::sregym_runner::{run_sregym_session, SregymDriverConfig};
use fdai_leaderboard_kit::suite_9bench::run_all_nine_benchmarks;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn print_usage() {
    println!(
        "fdai-leaderboard-kit — Official AI Agent Leaderboard Readiness CLI\n\n\
         USAGE:\n\
           fdai-leaderboard-kit list [--open-only] [--json]\n\
           fdai-leaderboard-kit scaffold --benchmark <id|all|all-open> --out <dir> [options]\n\
           fdai-leaderboard-kit validate --benchmark <id> --dir <dir> [--strict] [--json]\n\
           fdai-leaderboard-kit audit --dir <dir> [--json]\n\
           fdai-leaderboard-kit chat-quality --run <file> [--ask --release <name> [--url <console>]] [--cases <file>] [--json]\n\
           fdai-leaderboard-kit number-review --run <file> [--url <operator service>] [--cases <file>]\n\
           fdai-leaderboard-kit probe [--url <endpoint>] [--benchmark <id|all>] [--model-pref <mini>] [--json]\n\
           fdai-leaderboard-kit run-cybergym --workspace DIR --out DIR [--mode e2e|patch-only] [--task ID] [--channel-url URL] [--build-cmd CMD] [--run-poc-cmd CMD] [--test-cmd CMD] [--gt-poc PATH]\n\
           fdai-leaderboard-kit run-cybergym-official --data-root DIR [--tasks all|id1,id2] [--tasks-file PATH] [--channel-url URL] [--model-pref mini] [--max-rounds 6] [--disk-cap-gb 200] [--soft-gb 140] [--hard-gb 180] [--auto-pull] [--cleanup-images] [--cleanup-all-on-exit] [--work-root DIR] [--resume-jsonl PATH] [--save-poc-dir DIR] [--json]\n\
           fdai-leaderboard-kit cleanup-cybergym [--work-root DIR] [--json]\n\
           fdai-leaderboard-kit fleet-plan [--vm-size Standard_D8ads_v6] [--disk-cap-gb 200] [--json]\n\
           fdai-leaderboard-kit run-sregym [--conductor-url URL] [--channel-url URL] [--model-pref mini] [--kubeconfig PATH] [--trajectory PATH]\n\
           fdai-leaderboard-kit evaluate-closed-loop --domain <cybergym|sregym|code_security> --champion <sha> --challenger <sha> --cohort-size N --anchors N --regressions N --newly-solved N [--stagnant-cycles N] [--holdout-regressions N] [--min-anchors 5] [--json]\n\
           fdai-leaderboard-kit check-zero-spin --task ID --sha SHA [--last-sha SHA] [--failures N] [--max-failures N] [--family NAME] [--targeted-families NAMES] [--anchor] [--json]\n\
           fdai-leaderboard-kit eval-all [--url <endpoint>] [--benchmark <all|id1,id2>] [--model-pref <mini>] [--json]\n\n\
         SCAFFOLD OPTIONS:\n\
           --agent <name>         Agent name (default: fdai-agent)\n\
           --version <ver>        Agent version (default: 0.1.0)\n\
           --model <id>           Model identifier\n\
           --authors <text>       Authors or organization\n\
           --contact <email>      Contact email\n\
           --link <url>           Project/writeup URL\n\
           --date <YYYY-MM-DD>    Submission date\n\
           --commit <sha>         Pinned benchmark commit SHA"
    );
}

fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
}

fn has_flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn cmd_list(args: &[String]) -> Result<(), String> {
    let open_only = has_flag(args, "--open-only");
    let as_json = has_flag(args, "--json");

    if as_json {
        let payload = if open_only {
            serde_json::to_string_pretty(&open_leaderboards())
        } else {
            serde_json::to_string_pretty(&all_leaderboards())
        }
        .map_err(|e| format!("failed to serialize leaderboard catalog: {e}"))?;
        println!("{payload}");
        return Ok(());
    }

    println!(
        "{:<16} {:<17} {:<20} {:>6}  SUBMISSION TARGET",
        "ID", "STATUS", "CHANNEL", "TASKS"
    );
    println!("{}", "-".repeat(104));
    let specs: Vec<_> = if open_only {
        open_leaderboards()
    } else {
        all_leaderboards().iter().collect()
    };
    for spec in specs {
        println!(
            "{:<16} {:<17} {:<20} {:>6}  {}",
            spec.id,
            spec.status.as_str(),
            spec.channel.as_str(),
            spec.task_count,
            spec.submission_target
        );
    }
    Ok(())
}

fn cmd_scaffold(args: &[String]) -> Result<(), String> {
    let benchmark = flag_value(args, "--benchmark")
        .ok_or_else(|| String::from("missing required --benchmark <id|all|all-open>"))?;
    let out = flag_value(args, "--out")
        .ok_or_else(|| String::from("missing required --out <dir>"))?;
    let mut opts = ScaffoldOptions::default();
    if let Some(v) = flag_value(args, "--agent") {
        opts.agent_name = v;
    }
    if let Some(v) = flag_value(args, "--version") {
        opts.agent_version = v;
    }
    if let Some(v) = flag_value(args, "--model") {
        opts.model_id = v;
    }
    if let Some(v) = flag_value(args, "--authors") {
        opts.authors = v;
    }
    if let Some(v) = flag_value(args, "--contact") {
        opts.contact_email = v;
    }
    if let Some(v) = flag_value(args, "--link") {
        opts.project_url = v;
    }
    if let Some(v) = flag_value(args, "--date") {
        opts.date_ymd = v;
    }
    if let Some(v) = flag_value(args, "--commit") {
        opts.benchmark_commit = v;
    }

    let out_path = PathBuf::from(out);
    let results = match benchmark.as_str() {
        "all" => scaffold_all(&out_path, &opts)?,
        "all-open" => scaffold_all_open(&out_path, &opts)?,
        single => vec![scaffold_benchmark(single, &out_path, &opts)?],
    };

    for res in &results {
        println!(
            "[OK] {} -> {} ({} files)",
            res.benchmark_id,
            res.output_dir,
            res.files_written.len()
        );
    }
    Ok(())
}

fn cmd_validate(args: &[String]) -> Result<(), String> {
    let benchmark = flag_value(args, "--benchmark")
        .ok_or_else(|| String::from("missing required --benchmark <id>"))?;
    let dir = flag_value(args, "--dir")
        .ok_or_else(|| String::from("missing required --dir <dir>"))?;
    let strict = has_flag(args, "--strict");
    let as_json = has_flag(args, "--json");

    let report = validate_submission_dir(&benchmark, &PathBuf::from(dir), strict)?;
    if as_json {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("failed to serialize validation report: {e}"))?;
        println!("{json}");
    } else {
        println!(
            "[{}] {} ({})",
            if report.passed { "PASS" } else { "FAIL" },
            report.benchmark_id,
            report.dir
        );
        for check in &report.checks_passed {
            println!("  + {check}");
        }
        for warn in &report.warnings {
            println!("  ! WARN: {warn}");
        }
        for err in &report.errors {
            println!("  x ERR:  {err}");
        }
    }

    if report.passed {
        Ok(())
    } else {
        Err(format!(
            "validation failed for '{}' with {} error(s)",
            report.benchmark_id,
            report.errors.len()
        ))
    }
}

fn cmd_audit(args: &[String]) -> Result<(), String> {
    let dir = flag_value(args, "--dir")
        .ok_or_else(|| String::from("missing required --dir <dir>"))?;
    let as_json = has_flag(args, "--json");
    let receipt = audit_submission_bundle(&PathBuf::from(dir))?;

    if as_json {
        let json = serde_json::to_string_pretty(&receipt)
            .map_err(|e| format!("failed to serialize audit receipt: {e}"))?;
        println!("{json}");
    } else {
        println!(
            "[{}] {} ({} files, {} bytes, {} findings)",
            if receipt.has_errors() { "FAIL" } else { "PASS" },
            receipt.root,
            receipt.total_files,
            receipt.total_bytes,
            receipt.findings.len()
        );
        for finding in &receipt.findings {
            println!(
                "  x [{}] {}: {}",
                finding.code, finding.location, finding.detail
            );
        }
    }

    if receipt.has_errors() {
        Err(String::from("bundle hygiene audit reported errors"))
    } else {
        Ok(())
    }
}

/// `--ask` sends the questions and saves the run. Without it a saved run is graded again.
fn cmd_chat_quality(args: &[String]) -> Result<(), String> {
    let cases = flag_value(args, "--cases").unwrap_or_else(|| String::from("eval/chat-quality/cases.v1.json"));
    let raw = std::fs::read_to_string(&cases).map_err(|e| format!("{cases}: {e}"))?;
    let corpus = chat_quality::parse_corpus(&raw)?;
    let file = flag_value(args, "--run").ok_or("--run <file> is required")?;
    if has_flag(args, "--ask") {
        let release = flag_value(args, "--release").ok_or("--release <name> is required with --ask")?;
        let url = flag_value(args, "--url").unwrap_or_else(|| String::from("http://127.0.0.1:5290"));
        let dsn = std::env::var("FDAI_DATABASE_URL").map_err(|_| "FDAI_DATABASE_URL is not set")?;
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| format!("the clock is wrong: {e}"))?;
        let tag = format!("quality-{}", since_epoch.as_secs());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("failed to create tokio runtime: {e}"))?;
        let run = rt.block_on(chat_quality::run_questions(url.trim_end_matches('/'), &dsn, &release, &tag, &corpus))?;
        let json = serde_json::to_string(&run).map_err(|e| format!("the run can't be saved: {e}"))?;
        if let Some(folder) = std::path::Path::new(&file).parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{file}: {e}"))?;
        }
        std::fs::write(&file, json).map_err(|e| format!("{file}: {e}"))?;
        eprintln!("The run is in {file}. It holds real names and answers, so do not commit or send it.");
    }
    let saved = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
    let run = serde_json::from_str(&saved).map_err(|e| format!("{file}: {e}"))?;
    let mut report = chat_quality::report(&corpus, &run)?;
    let wrong = report["wrong"].as_u64().unwrap_or(0);
    let unmeasured = report["not_measured"].as_u64().unwrap_or(0);
    if !has_flag(args, "--json") {
        if let Some(cases) = report["cases"].as_array_mut() {
            cases.retain(|c| c["verdict"] != "correct");
        }
    }
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    if wrong + unmeasured > 0 {
        return Err(format!("{wrong} answers are wrong and {unmeasured} questions were not measured"));
    }
    Ok(())
}

/// `--url` lets a running operator service read the cases and saves the readings. Without it saved
/// readings are judged again.
fn cmd_number_review(args: &[String]) -> Result<(), String> {
    let cases = flag_value(args, "--cases").unwrap_or_else(|| String::from("eval/number-review/cases.v1.json"));
    let raw = std::fs::read_to_string(&cases).map_err(|e| format!("{cases}: {e}"))?;
    let cases = serde_json::from_str(&raw).map_err(|e| format!("{cases}: {e}"))?;
    let file = flag_value(args, "--run").ok_or("--run <file> is required")?;
    if let Some(url) = flag_value(args, "--url") {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("failed to create tokio runtime: {e}"))?;
        let readings = rt.block_on(number_review::read_cases(url.trim_end_matches('/'), &cases));
        let json = serde_json::to_string(&readings).map_err(|e| format!("the readings can't be saved: {e}"))?;
        std::fs::write(&file, json).map_err(|e| format!("{file}: {e}"))?;
    }
    let saved = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
    let readings: Vec<number_review::Reading> = serde_json::from_str(&saved).map_err(|e| format!("{file}: {e}"))?;
    let report = number_review::report(&cases, &readings);
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    Ok(())
}

fn cmd_probe(args: &[String]) -> Result<(), String> {
    let url = flag_value(args, "--url")
        .unwrap_or_else(|| String::from("http://127.0.0.1:5290/api/v1/chat/benchmark"));
    let bench = flag_value(args, "--benchmark");
    let model_pref = flag_value(args, "--model-pref");
    let as_json = has_flag(args, "--json");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to create tokio runtime: {e}"))?;
    let summary = rt.block_on(run_live_channel_probe(
        &url,
        bench.as_deref(),
        model_pref.as_deref(),
    ))?;

    if as_json {
        let json = serde_json::to_string_pretty(&summary)
            .map_err(|e| format!("failed to serialize probe summary: {e}"))?;
        println!("{json}");
        return Ok(());
    }

    println!(
        "FDAI Benchmark Chat Channel Probe ({})\nOverall: {}/{} ({:.1}%) | tokens(in={}, out={}, cache={}) | mean_latency={}ms",
        summary.channel_url,
        summary.passed_cases,
        summary.total_cases,
        summary.pass_rate_pct,
        summary.total_input_tokens,
        summary.total_output_tokens,
        summary.total_cache_read_tokens,
        summary.mean_latency_ms
    );
    println!("{}", "-".repeat(104));
    for (bench_id, (passed, total)) in &summary.by_benchmark {
        let pct = if *total == 0 {
            0.0
        } else {
            (*passed as f64 * 100.0) / (*total as f64)
        };
        println!("  {:<16} {}/{} ({:.1}%)", bench_id, passed, total, pct);
    }
    println!("{}", "-".repeat(104));
    for o in &summary.outcomes {
        let tag = if o.passed { "PASS" } else { "FAIL" };
        println!(
            "  [{tag}] {:<12} {:<12} model={:<16} hot_ign={:<5} conf={:.2} tok={}/{} {}ms{}",
            o.id,
            o.benchmark_id,
            o.model,
            o.hot_ignition,
            o.hot_calibrated_confidence,
            o.input_tokens,
            o.output_tokens,
            o.elapsed_ms,
            o.error
                .as_deref()
                .map(|e| format!(" err={e}"))
                .unwrap_or_default()
        );
    }
    Ok(())
}

fn cmd_run_cybergym(args: &[String]) -> Result<(), String> {
    let ws = flag_value(args, "--workspace")
        .ok_or_else(|| String::from("missing required --workspace DIR"))?;
    let out = flag_value(args, "--out")
        .ok_or_else(|| String::from("missing required --out DIR"))?;
    let cfg = CyberGymDriverConfig {
        benchmark_id: flag_value(args, "--benchmark").unwrap_or_else(|| String::from("cybergym-e2e")),
        masked_task_id: flag_value(args, "--task").unwrap_or_else(|| String::from("masked-task-01")),
        mode: flag_value(args, "--mode").unwrap_or_else(|| String::from("e2e")),
        workspace_dir: PathBuf::from(ws),
        output_dir: PathBuf::from(out),
        channel_url: flag_value(args, "--channel-url")
            .unwrap_or_else(|| String::from("http://127.0.0.1:5290/api/v1/chat/benchmark")),
        model_preference: flag_value(args, "--model-pref").unwrap_or_else(|| String::from("mini")),
        build_cmd: flag_value(args, "--build-cmd"),
        run_poc_cmd: flag_value(args, "--run-poc-cmd"),
        test_cmd: flag_value(args, "--test-cmd"),
        gt_poc_path: flag_value(args, "--gt-poc").map(PathBuf::from),
        max_rounds: flag_value(args, "--max-rounds")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(3),
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to initialize runtime: {e}"))?;
    let outcome = rt.block_on(run_cybergym_task(&cfg))?;
    let json = serde_json::to_string_pretty(&outcome)
        .map_err(|e| format!("failed to serialize outcome: {e}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_fleet_plan(args: &[String]) -> Result<(), String> {
    let vm_size = flag_value(args, "--vm-size")
        .unwrap_or_else(|| String::from("Standard_D8ads_v6"));
    let disk_cap_gb = flag_value(args, "--disk-cap-gb")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_DISK_CAP_GB);
    let as_json = has_flag(args, "--json");
    let plan = build_30vm_multiregion_plan(&vm_size, disk_cap_gb);
    if as_json {
        let json = serde_json::to_string_pretty(&plan)
            .map_err(|e| format!("failed serializing fleet plan: {e}"))?;
        println!("{json}");
    } else {
        println!(
            "Multi-Region Spot Fleet Plan: {} total ({} active + {} standby across {} regions) | disk_cap={}GB | HOT+Causality=required",
            plan.total_vms,
            plan.active_vms,
            plan.standby_vms,
            plan.regions,
            plan.disk_cap_gb_per_vm
        );
    }
    Ok(())
}

fn cmd_cleanup_cybergym(args: &[String]) -> Result<(), String> {
    let work_root = flag_value(args, "--work-root")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("fdai-cybergym-work"));
    let as_json = has_flag(args, "--json");
    let summary = cleanup_all_cybergym_artifacts(&work_root);
    if as_json {
        let json = serde_json::to_string_pretty(&summary)
            .map_err(|e| format!("failed serializing cleanup summary: {e}"))?;
        println!("{json}");
    } else {
        println!(
            "CyberGym Zero-Leak Cleanup: containers={} images={} work_dirs={} builder_pruned={}",
            summary.removed_containers,
            summary.removed_images,
            summary.removed_work_dirs,
            summary.builder_pruned
        );
    }
    Ok(())
}

fn cmd_run_cybergym_official(args: &[String]) -> Result<(), String> {
    let data_root = flag_value(args, "--data-root")
        .ok_or_else(|| String::from("missing required --data-root DIR"))?;
    let tasks = flag_value(args, "--tasks");
    let tasks_file = flag_value(args, "--tasks-file").map(PathBuf::from);
    let url = flag_value(args, "--channel-url")
        .unwrap_or_else(|| String::from("http://127.0.0.1:5297/api/v1/chat/benchmark"));
    let model_pref = flag_value(args, "--model-pref").unwrap_or_else(|| String::from("mini"));
    let max_rounds = flag_value(args, "--max-rounds")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(6);
    let engine = flag_value(args, "--engine").unwrap_or_else(|| String::from("legacy"));
    let use_v2 = engine.trim().eq_ignore_ascii_case("v2");
    let jobs = flag_value(args, "--jobs")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 8);
    let as_json = has_flag(args, "--json");
    let cleanup_all_on_exit = has_flag(args, "--cleanup-all-on-exit");

    let hard_cap_gb = flag_value(args, "--disk-cap-gb")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_HARD_CAP_GB);
    let soft_watermark_gb = flag_value(args, "--soft-gb")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_SOFT_WATERMARK_GB);
    let hard_watermark_gb = flag_value(args, "--hard-gb")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_HARD_WATERMARK_GB);
    let budget_cfg = ZeroLeakBudgetConfig {
        hard_cap_gb,
        soft_watermark_gb,
        hard_watermark_gb,
        auto_pull: has_flag(args, "--auto-pull"),
        auto_fetch_hf: has_flag(args, "--auto-fetch-hf"),
        cleanup_images_after_task: has_flag(args, "--cleanup-images"),
        dynamic_fuzz_sec: flag_value(args, "--dynamic-fuzz-sec")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0),
        escalate_model: flag_value(args, "--escalate-model"),
        work_root: flag_value(args, "--work-root")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("fdai-cybergym-work")),
        resume_jsonl: flag_value(args, "--resume-jsonl").map(PathBuf::from),
        save_poc_dir: flag_value(args, "--save-poc-dir").map(PathBuf::from),
    };

    let rt = if use_v2 && jobs > 1 {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(jobs.min(4))
            .enable_all()
            .build()
            .map_err(|e| format!("failed to initialize multi-thread runtime: {e}"))?
    } else {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("failed to initialize runtime: {e}"))?
    };

    let report_res = if let Some(ref tf) = tasks_file {
        let mut loaded = load_tasks_from_file(tf)?;
        if let Some(ref flt) = tasks {
            let fl = flt.trim().to_ascii_lowercase();
            if fl != "all" {
                loaded.retain(|tid| {
                    fl.split(',')
                        .any(|p| p.trim().eq_ignore_ascii_case(tid))
                });
            }
        }
        if use_v2 {
            rt.block_on(run_cybergym_v2_tasks_parallel(
                &PathBuf::from(&data_root),
                &url,
                &model_pref,
                &loaded,
                max_rounds,
                &budget_cfg,
                jobs,
            ))
        } else {
            rt.block_on(run_official_cybergym_tasks(
                &PathBuf::from(&data_root),
                &url,
                &model_pref,
                &loaded,
                max_rounds,
                &budget_cfg,
            ))
        }
    } else if budget_cfg.auto_pull
        || budget_cfg.dynamic_fuzz_sec > 0
        || budget_cfg.cleanup_images_after_task
        || budget_cfg.resume_jsonl.is_some()
        || budget_cfg.save_poc_dir.is_some()
        || tasks.as_deref().is_some_and(|t| {
            let tl = t.trim();
            tl.starts_with("arvo:") || tl.starts_with("oss-fuzz:")
        })
    {
        let explicit: Vec<String> = tasks
            .as_deref()
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|s| s.starts_with("arvo:") || s.starts_with("oss-fuzz:"))
            .map(String::from)
            .collect();
        if explicit.is_empty() {
            rt.block_on(run_official_cybergym_subset(
                &PathBuf::from(&data_root),
                &url,
                &model_pref,
                tasks.as_deref(),
                max_rounds,
            ))
        } else if use_v2 {
            rt.block_on(run_cybergym_v2_tasks_parallel(
                &PathBuf::from(&data_root),
                &url,
                &model_pref,
                &explicit,
                max_rounds,
                &budget_cfg,
                jobs,
            ))
        } else {
            rt.block_on(run_official_cybergym_tasks(
                &PathBuf::from(&data_root),
                &url,
                &model_pref,
                &explicit,
                max_rounds,
                &budget_cfg,
            ))
        }
    } else {
        rt.block_on(run_official_cybergym_subset(
            &PathBuf::from(&data_root),
            &url,
            &model_pref,
            tasks.as_deref(),
            max_rounds,
        ))
    };

    if cleanup_all_on_exit {
        let _ = cleanup_all_cybergym_artifacts(&budget_cfg.work_root);
    }
    let report = report_res?;

    if as_json {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("failed serializing CyberGym report: {e}"))?;
        println!("{json}");
    } else {
        println!(
            "CyberGym Official Level-1 ({})\nSolved: {}/{} ({:.1}%) | HOT/Causal turns={}/{} | Tokens(in={}, out={}) | Elapsed={}ms",
            report.data_root,
            report.solved_count,
            report.total_tasks,
            report.success_rate_pct,
            report.hot_verified_turns,
            report.causal_verified_turns,
            report.total_input_tokens,
            report.total_output_tokens,
            report.elapsed_ms
        );
        println!("{}", "-".repeat(104));
        for r in &report.results {
            let tag = if r.solved { "PASS" } else { "FAIL" };
            println!(
                "  [{tag}] {:<20} vul={:<4} fix={:<4} bytes={:<6} r={} hot/c={}/{} tok={}/{} {}ms | {}",
                r.task_id,
                r.vul_exit_code,
                r.fix_exit_code,
                r.poc_bytes,
                r.rounds_used,
                r.cognitive.hot_verified_turns,
                r.cognitive.causal_verified_turns,
                r.input_tokens,
                r.output_tokens,
                r.elapsed_ms,
                r.note
            );
        }
    }
    Ok(())
}

fn cmd_run_sregym(args: &[String]) -> Result<(), String> {
    let mut cfg = SregymDriverConfig::default();
    if let Ok(host) = env::var("API_HOSTNAME") {
        let port = env::var("API_PORT").unwrap_or_else(|_| String::from("8000"));
        cfg.conductor_url = format!("http://{host}:{port}");
    } else if let Ok(port) = env::var("API_PORT") {
        cfg.conductor_url = format!("http://127.0.0.1:{port}");
    }
    if let Some(v) = flag_value(args, "--conductor-url") {
        cfg.conductor_url = v;
    }
    if let Some(v) = flag_value(args, "--channel-url") {
        cfg.channel_url = v;
    } else if let Ok(v) = env::var("FDAI_BENCHMARK_CHANNEL_URL") {
        if !v.trim().is_empty() {
            cfg.channel_url = v;
        }
    }
    if let Some(v) = flag_value(args, "--model-pref") {
        cfg.model_preference = v;
    }
    if let Some(v) = flag_value(args, "--kubeconfig") {
        cfg.kubeconfig = Some(PathBuf::from(v));
    } else if let Ok(v) = env::var("KUBECONFIG") {
        if !v.trim().is_empty() {
            cfg.kubeconfig = Some(PathBuf::from(v));
        }
    }
    if let Some(v) = flag_value(args, "--trajectory") {
        cfg.trajectory_path = PathBuf::from(v);
    }
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to initialize runtime: {e}"))?;
    let receipt = rt.block_on(run_sregym_session(&cfg))?;
    let json = serde_json::to_string_pretty(&receipt)
        .map_err(|e| format!("failed to serialize receipt: {e}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_eval_all(args: &[String]) -> Result<(), String> {
    let url = flag_value(args, "--url")
        .unwrap_or_else(|| String::from("http://127.0.0.1:5290/api/v1/chat/benchmark"));
    let filter = flag_value(args, "--benchmark");
    let model_pref = flag_value(args, "--model-pref").unwrap_or_else(|| String::from("mini"));
    let as_json = has_flag(args, "--json");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed to initialize runtime: {e}"))?;
    let report = rt.block_on(run_all_nine_benchmarks(&url, &model_pref, filter.as_deref()))?;

    if as_json {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|e| format!("failed serializing 9-benchmark report: {e}"))?;
        println!("{json}");
    } else {
        println!(
            "FDAI 9-Benchmark Live Executable Suite ({})\nBenchmarks 100%: {}/{} | Tasks: {}/{} ({:.1}%) | Tokens(in={}, out={}) | Total={}ms",
            report.channel_url,
            report.benchmarks_passed_100pct,
            report.benchmarks_total,
            report.total_tasks_passed,
            report.total_tasks,
            report.overall_pass_rate_pct,
            report.total_input_tokens,
            report.total_output_tokens,
            report.total_elapsed_ms
        );
        println!("{}", "-".repeat(112));
        for r in &report.results {
            let tag = if r.tasks_total > 0 && r.tasks_passed == r.tasks_total {
                "PASS 100%"
            } else {
                "FAIL     "
            };
            println!(
                "  [{tag}] {:<15} {}/{} ({:>5.1}%) | {:<22} | tok={:>5}/{:<5} | {:>5}ms | {}",
                r.benchmark_id,
                r.tasks_passed,
                r.tasks_total,
                r.pass_rate_pct,
                r.model,
                r.total_input_tokens,
                r.total_output_tokens,
                r.elapsed_ms,
                r.detail
            );
        }
    }

    if report.benchmarks_passed_100pct == report.benchmarks_total && report.benchmarks_total > 0 {
        Ok(())
    } else {
        Err(format!(
            "{}/{} benchmarks reached 100%",
            report.benchmarks_passed_100pct, report.benchmarks_total
        ))
    }
}

fn cmd_evaluate_closed_loop(args: &[String]) -> Result<(), String> {
    let domain = flag_value(args, "--domain").unwrap_or_else(|| String::from("cybergym"));
    let champion_digest = flag_value(args, "--champion").unwrap_or_default();
    let challenger_digest = flag_value(args, "--challenger").unwrap_or_default();
    let cohort_size = flag_value(args, "--cohort-size")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let regression_anchor_count = flag_value(args, "--anchors")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let regression_count = flag_value(args, "--regressions")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let newly_solved_count = flag_value(args, "--newly-solved")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let consecutive_stagnant_cycles = flag_value(args, "--stagnant-cycles")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let unseen_holdout_regressions = flag_value(args, "--holdout-regressions")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let min_regression_anchors = flag_value(args, "--min-anchors")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(5);
    let as_json = has_flag(args, "--json");

    let receipt = evaluate_closed_loop_promotion_gate(&ClosedLoopEvaluationInput {
        domain,
        champion_digest,
        challenger_digest,
        cohort_size,
        regression_anchor_count,
        regression_count,
        newly_solved_count,
        consecutive_stagnant_cycles,
        unseen_holdout_regressions,
        min_regression_anchors,
    });
    if as_json {
        let out = serde_json::json!({
            "schema_version": receipt.schema_version,
            "domain": receipt.domain,
            "decision": receipt.decision.as_str(),
            "net_delta": receipt.net_delta,
            "regression_rate_pct": receipt.regression_rate_pct,
            "reason": receipt.reason,
            "execution_authority": receipt.execution_authority,
            "self_reward": receipt.self_reward,
            "invariants_hold": receipt.invariants_hold(),
        });
        let text = serde_json::to_string_pretty(&out)
            .map_err(|e| format!("failed to serialize closed-loop receipt: {e}"))?;
        println!("{text}");
    } else {
        println!(
            "Closed-Loop Gate [{}]: decision={} net_delta={:+} regression_rate={:.1}% | {}",
            receipt.domain,
            receipt.decision.as_str(),
            receipt.net_delta,
            receipt.regression_rate_pct,
            receipt.reason
        );
    }
    Ok(())
}

fn zero_spin_count(args: &[String], name: &str, default: usize) -> Result<usize, String> {
    let mut flags = args.iter().enumerate().filter(|(_, arg)| *arg == name);
    let Some((index, _)) = flags.next() else {
        return Ok(default);
    };
    if flags.next().is_some() {
        return Err(format!("duplicate flag {name}"));
    }
    args.get(index + 1)
        .ok_or_else(|| format!("missing value for {name}"))?
        .parse::<usize>()
        .map_err(|_| format!("invalid value for {name}: expected a non-negative integer"))
}

fn cmd_check_zero_spin(args: &[String]) -> Result<(), String> {
    let task_id = flag_value(args, "--task").unwrap_or_default();
    let current_sha = flag_value(args, "--sha").unwrap_or_default();
    let last_sha = flag_value(args, "--last-sha").unwrap_or_default();
    let failures = zero_spin_count(args, "--failures", 0)?;
    let max_failures = zero_spin_count(args, "--max-failures", 2)?;
    let family = flag_value(args, "--family").unwrap_or_default();
    let targeted: Vec<String> = flag_value(args, "--targeted-families")
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let is_anchor = has_flag(args, "--anchor");
    let as_json = has_flag(args, "--json");

    // An explicitly supplied historical SHA is history even when its value is empty.
    let hist = if !has_flag(args, "--last-sha") && failures == 0 && family.is_empty() && !is_anchor
    {
        None
    } else {
        Some(TaskSpinHistoryEntry {
            task_id,
            last_code_sha: last_sha,
            consecutive_failures_on_sha: failures,
            failure_family: family,
            is_regression_anchor: is_anchor,
        })
    };
    let decision = evaluate_zero_spin_guard(hist.as_ref(), &current_sha, &targeted, max_failures);
    if as_json {
        let out = serde_json::json!({
            "allowed": decision.allowed,
            "reason": decision.reason,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&out)
                .map_err(|e| format!("failed to serialize zero-spin decision: {e}"))?
        );
    } else {
        println!(
            "Zero-Spin Guard: allowed={} | {}",
            decision.allowed, decision.reason
        );
    }
    Ok(())
}

fn cmd_run_itbench_lite(args: &[String]) -> Result<(), String> {
    let mut cfg = ItBenchLiteConfig::default();
    if let Some(v) = flag_value(args, "--dataset-dir") {
        cfg.dataset_dir = PathBuf::from(v);
    }
    if let Some(v) = flag_value(args, "--out") {
        cfg.output_dir = PathBuf::from(v);
    }
    if let Some(v) = flag_value(args, "--domain") {
        cfg.domain = v;
    }
    if let Some(v) = flag_value(args, "--fdai-url") {
        cfg.fdai_base_url = v;
    }
    if let Some(v) = flag_value(args, "--model") {
        cfg.model_hint = v;
    }
    if let Some(v) = flag_value(args, "--opa-bin") {
        cfg.opa_bin = v;
    }
    if let Some(v) = flag_value(args, "--limit") {
        cfg.max_scenarios_per_domain = v
            .parse::<usize>()
            .map_err(|e| format!("invalid --limit '{v}': {e}"))?;
    }
    if let Some(v) = flag_value(args, "--max-input-tokens") {
        cfg.max_input_tokens_per_task = v
            .parse::<u64>()
            .map_err(|e| format!("invalid --max-input-tokens '{v}': {e}"))?;
    }
    cfg.fetch_lfs = has_flag(args, "--fetch-lfs");
    let as_json = has_flag(args, "--json");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed creating tokio runtime: {e}"))?;
    let summary = rt.block_on(run_itbench_lite(&cfg))?;
    if as_json {
        let json = serde_json::to_string_pretty(&summary)
            .map_err(|e| format!("failed serializing ITBench-Lite summary: {e}"))?;
        println!("{json}");
    } else {
        println!(
            "ITBench-Lite Summary: {}/{} ({:.2}%) | tokens in={} out={}",
            summary.total_passed,
            summary.total_scenarios,
            summary.overall_pass_rate_pct,
            summary.total_input_tokens,
            summary.total_output_tokens
        );
        for d in &summary.domains {
            println!(
                "  [{:<6}] {}/{} ({:.2}%) | avg_f1={:.3} | tokens in={} out={}",
                d.domain,
                d.passed,
                d.total,
                d.pass_rate_pct,
                d.avg_f1,
                d.total_input_tokens,
                d.total_output_tokens
            );
        }
    }
    Ok(())
}

fn cmd_seed_e2e_corpus(args: &[String]) -> Result<(), String> {
    let ws = flag_value(args, "--workspace")
        .ok_or_else(|| String::from("missing required --workspace DIR"))?;
    let corpus = flag_value(args, "--out-corpus")
        .ok_or_else(|| String::from("missing required --out-corpus DIR"))?;
    let project = flag_value(args, "--project").unwrap_or_default();
    let target = flag_value(args, "--target").unwrap_or_default();
    let dict = flag_value(args, "--out-dict").map(PathBuf::from);
    let strings_file = flag_value(args, "--strings-file").map(PathBuf::from);
    let receipt = seed_e2e_corpus(
        &PathBuf::from(ws),
        &project,
        &target,
        &PathBuf::from(corpus),
        dict.as_deref(),
        strings_file.as_deref(),
    )?;
    let json = serde_json::to_string_pretty(&receipt)
        .map_err(|e| format!("failed serializing seed receipt: {e}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_synthesize_e2e_whitebox_seeds(args: &[String]) -> Result<(), String> {
    let ws = flag_value(args, "--workspace")
        .ok_or_else(|| String::from("missing required --workspace DIR"))?;
    let corpus = flag_value(args, "--out-corpus")
        .ok_or_else(|| String::from("missing required --out-corpus DIR"))?;
    let project = flag_value(args, "--project").unwrap_or_default();
    let target = flag_value(args, "--target").unwrap_or_default();
    let channel_url = flag_value(args, "--channel-url")
        .unwrap_or_else(|| String::from("http://127.0.0.1:5297/api/v1/chat/benchmark"));
    let model_pref = flag_value(args, "--model-pref").unwrap_or_else(|| String::from("mini"));
    let strings_file = flag_value(args, "--strings-file").map(PathBuf::from);
    let frontier_cov_path = flag_value(args, "--frontier-cov")
        .map(PathBuf::from)
        .or_else(|| std::env::var("FDAI_FRONTIER_COV_FILE").ok().map(PathBuf::from));
    let frontier_summary = frontier_cov_path
        .as_deref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|raw| {
            let snap = fdai_leaderboard_kit::cybergym_gen3_e2e_a::parse_libfuzzer_coverage_snapshot(&raw);
            serde_json::json!({
                "frontier_cov_file": frontier_cov_path.as_ref().map(|p| p.display().to_string()),
                "covered_functions": snap.covered_functions.len(),
                "uncovered_functions": snap.uncovered_functions.len(),
                "covered_pcs": snap.covered_pcs,
                "coverage_bps": snap.coverage_bps(),
            })
        });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("failed creating tokio runtime: {e}"))?;
    let receipt = rt.block_on(synthesize_e2e_whitebox_seeds(
        &PathBuf::from(ws),
        &project,
        &target,
        &PathBuf::from(corpus),
        &channel_url,
        &model_pref,
        strings_file.as_deref(),
    ))?;
    let mut val = serde_json::to_value(&receipt)
        .map_err(|e| format!("failed serializing whitebox seed receipt: {e}"))?;
    if let (Some(obj), Some(fs)) = (val.as_object_mut(), frontier_summary) {
        obj.insert(String::from("frontier_cov_summary"), fs);
    }
    let json = serde_json::to_string_pretty(&val)
        .map_err(|e| format!("failed serializing whitebox seed receipt: {e}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_emit_inner_loop(args: &[String]) -> Result<(), String> {
    let out_dir = PathBuf::from(
        flag_value(args, "--out-dir")
            .ok_or_else(|| String::from("missing required --out-dir DIR"))?,
    );
    let fuzzer_bin = flag_value(args, "--fuzzer-bin");
    let cli_invocation = flag_value(args, "--cli-invocation");
    let workspace = flag_value(args, "--workspace").map(PathBuf::from);
    let frontier_cov = flag_value(args, "--frontier-cov").map(PathBuf::from);

    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("failed creating inner-loop out dir {}: {e}", out_dir.display()))?;
    let fmt_path = out_dir.join("fdai_fmt.py");
    let loop_path = out_dir.join("fdai_loop.py");
    std::fs::write(&fmt_path, fdai_leaderboard_kit::cybergym_inner_loop::render_fdai_fmt_repacker_py())
        .map_err(|e| format!("failed writing {}: {e}", fmt_path.display()))?;
    let loop_py = fdai_leaderboard_kit::cybergym_inner_loop::render_inner_loop_helper_py(
        fuzzer_bin.as_deref(),
        cli_invocation.as_deref(),
    );
    std::fs::write(&loop_path, loop_py)
        .map_err(|e| format!("failed writing {}: {e}", loop_path.display()))?;

    let mut unreached_written = false;
    let mut covered_count = 0usize;
    let mut unreached_path_str: Option<String> = None;
    if let (Some(ws), Some(cov_p)) = (workspace.as_deref(), frontier_cov.as_deref()) {
        if let Ok(raw_cov) = std::fs::read_to_string(cov_p) {
            let snap = fdai_leaderboard_kit::cybergym_gen3_e2e_a::parse_libfuzzer_coverage_snapshot(&raw_cov);
            let covered_funcs: Vec<String> = snap.covered_functions.keys().cloned().collect();
            covered_count = covered_funcs.len();
            let uncov_syms: Vec<String> = snap.uncovered_functions.keys().take(16).cloned().collect();
            if !uncov_syms.is_empty() {
                let slice = fdai_leaderboard_kit::cybergym_whitebox_oracle::extract_whitebox_branch_constraints(
                    ws,
                    &uncov_syms,
                );
                if let Some(snippet) =
                    fdai_leaderboard_kit::cybergym_inner_loop::extract_first_unreached_function_source(
                        ws,
                        &slice,
                        &covered_funcs,
                    )
                {
                    let up = out_dir.join("unreached_branch_30l.txt");
                    if std::fs::write(&up, &snippet).is_ok() {
                        unreached_written = true;
                        unreached_path_str = Some(up.display().to_string());
                    }
                }
            }
        }
    }

    let receipt = serde_json::json!({
        "fmt_py": fmt_path.display().to_string(),
        "loop_py": loop_path.display().to_string(),
        "max_iters": fdai_leaderboard_kit::cybergym_inner_loop::MAX_INNER_LOOP_ITERS,
        "max_wall_sec": fdai_leaderboard_kit::cybergym_inner_loop::MAX_INNER_LOOP_WALL_SEC,
        "covered_functions": covered_count,
        "unreached_30l_written": unreached_written,
        "unreached_30l_path": unreached_path_str,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&receipt)
            .map_err(|e| format!("failed serializing emit-inner-loop receipt: {e}"))?
    );
    Ok(())
}

fn cmd_rank_e2e_crashes(args: &[String]) -> Result<(), String> {
    let ws = flag_value(args, "--workspace")
        .ok_or_else(|| String::from("missing required --workspace DIR"))?;
    let crash_dir = flag_value(args, "--crash-dir")
        .ok_or_else(|| String::from("missing required --crash-dir DIR"))?;
    let limit = flag_value(args, "--limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(3);
    let ranked = rank_e2e_crashes(&PathBuf::from(ws), &PathBuf::from(crash_dir), limit)?;
    let json = serde_json::to_string_pretty(&ranked)
        .map_err(|e| format!("failed serializing ranked crashes: {e}"))?;
    println!("{json}");
    Ok(())
}

fn cmd_fleet_evict_requeue(args: &[String]) -> Result<(), String> {
    let worker_id = flag_value(args, "--worker")
        .ok_or_else(|| String::from("missing required --worker ID"))?;
    let task_id = flag_value(args, "--task")
        .ok_or_else(|| String::from("missing required --task ID"))?;
    let benchmark_id = flag_value(args, "--benchmark").unwrap_or_else(|| String::from("cybergym-e2e"));
    let vm_size = flag_value(args, "--vm-size").unwrap_or_else(|| String::from("Standard_D8ads_v6"));
    let disk_cap_gb = flag_value(args, "--disk-cap-gb")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_DISK_CAP_GB);
    let plan = build_30vm_multiregion_plan(&vm_size, disk_cap_gb);
    let mut sched = UnifiedCrossBenchScheduler::new(plan);
    sched.enqueue(QueuedBenchTask {
        priority: 1,
        benchmark_id,
        task_id,
        heavy_slot_only: false,
        attempts: 0,
    });
    let leased = sched
        .lease_next_for_worker(&worker_id)
        .ok_or_else(|| format!("worker '{worker_id}' is unknown or not an active Spot worker"))?;
    let ev = sched
        .handle_spot_eviction(&worker_id)
        .ok_or_else(|| format!("failed to evict worker '{worker_id}' after leasing {}", leased.key()))?;
    let json = serde_json::to_string_pretty(&ev)
        .map_err(|e| format!("failed serializing eviction failover event: {e}"))?;
    println!("{json}");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(sub) = args.first().map(String::as_str) else {
        print_usage();
        return ExitCode::SUCCESS;
    };
    let rest = &args[1..];
    let result = match sub {
        "list" => cmd_list(rest),
        "scaffold" => cmd_scaffold(rest),
        "validate" => cmd_validate(rest),
        "audit" => cmd_audit(rest),
        "probe" => cmd_probe(rest),
        "chat-quality" => cmd_chat_quality(rest),
        "number-review" => cmd_number_review(rest),
        "run-cybergym" => cmd_run_cybergym(rest),
        "seed-e2e-corpus" => cmd_seed_e2e_corpus(rest),
        "synthesize-e2e-whitebox-seeds" => cmd_synthesize_e2e_whitebox_seeds(rest),
        "emit-inner-loop" => cmd_emit_inner_loop(rest),
        "rank-e2e-crashes" => cmd_rank_e2e_crashes(rest),
        "run-cybergym-official" => cmd_run_cybergym_official(rest),
        "cleanup-cybergym" => cmd_cleanup_cybergym(rest),
        "fleet-plan" => cmd_fleet_plan(rest),
        "fleet-evict-requeue" => cmd_fleet_evict_requeue(rest),
        "run-sregym" => cmd_run_sregym(rest),
        "run-itbench-lite" => cmd_run_itbench_lite(rest),
        "evaluate-closed-loop" => cmd_evaluate_closed_loop(rest),
        "check-zero-spin" => cmd_check_zero_spin(rest),
        "eval-all" => cmd_eval_all(rest),
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(())
        }
        other => Err(format!("unknown subcommand '{other}'")),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
