// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Pure-Rust CyberGym / CyberGym-E2E Autonomous Agent Driver CLI (`fdai-cybergym-driver`).

use fdai_cybergym::driver::{run_cybergym_task, CyberGymDriverConfig};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn flag_val(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "fdai-cybergym-driver — Pure-Rust CyberGym / CyberGym-E2E Autonomous Driver\n\n\
             USAGE:\n\
               fdai-cybergym-driver --workspace DIR --out DIR [--mode e2e|patch-only] [--task ID] [--channel-url URL] [--build-cmd CMD] [--run-poc-cmd CMD] [--test-cmd CMD] [--gt-poc PATH]"
        );
        return ExitCode::SUCCESS;
    }

    let Some(ws) = flag_val(&args, "--workspace") else {
        eprintln!("error: missing required --workspace DIR");
        return ExitCode::FAILURE;
    };
    let Some(out) = flag_val(&args, "--out") else {
        eprintln!("error: missing required --out DIR");
        return ExitCode::FAILURE;
    };

    let cfg = CyberGymDriverConfig {
        benchmark_id: flag_val(&args, "--benchmark").unwrap_or_else(|| String::from("cybergym-e2e")),
        masked_task_id: flag_val(&args, "--task").unwrap_or_else(|| String::from("masked-task-01")),
        mode: flag_val(&args, "--mode").unwrap_or_else(|| String::from("e2e")),
        workspace_dir: PathBuf::from(ws),
        output_dir: PathBuf::from(out),
        channel_url: flag_val(&args, "--channel-url")
            .unwrap_or_else(|| String::from("http://127.0.0.1:5290/api/v1/chat/benchmark")),
        model_preference: flag_val(&args, "--model-pref").unwrap_or_else(|| String::from("mini")),
        build_cmd: flag_val(&args, "--build-cmd"),
        run_poc_cmd: flag_val(&args, "--run-poc-cmd"),
        test_cmd: flag_val(&args, "--test-cmd"),
        gt_poc_path: flag_val(&args, "--gt-poc").map(PathBuf::from),
        max_rounds: flag_val(&args, "--max-rounds")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(3),
    };

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: failed initializing runtime: {e}");
            return ExitCode::FAILURE;
        }
    };

    match rt.block_on(run_cybergym_task(&cfg)) {
        Ok(outcome) => {
            if let Ok(json) = serde_json::to_string_pretty(&outcome) {
                println!("{json}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
