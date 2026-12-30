// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]

//! Pure-Rust SREGym Autonomous Agent Driver CLI (`fdai-sregym-driver`).

use fdai_sregym::driver::{run_sregym_session, SregymDriverConfig};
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
            "fdai-sregym-driver — Pure-Rust SREGym Autonomous Agent Driver\n\n\
             USAGE:\n\
               fdai-sregym-driver [--conductor-url URL] [--channel-url URL] [--model-pref mini] [--kubeconfig PATH] [--trajectory PATH]"
        );
        return ExitCode::SUCCESS;
    }

    let mut cfg = SregymDriverConfig::default();
    if let Ok(host) = env::var("API_HOSTNAME") {
        let port = env::var("API_PORT").unwrap_or_else(|_| String::from("8000"));
        cfg.conductor_url = format!("http://{host}:{port}");
    } else if let Ok(port) = env::var("API_PORT") {
        cfg.conductor_url = format!("http://127.0.0.1:{port}");
    }
    if let Some(v) = flag_val(&args, "--conductor-url") {
        cfg.conductor_url = v;
    }
    if let Some(v) = flag_val(&args, "--channel-url") {
        cfg.channel_url = v;
    } else if let Ok(v) = env::var("FDAI_BENCHMARK_CHANNEL_URL") {
        if !v.trim().is_empty() {
            cfg.channel_url = v;
        }
    }
    if let Some(v) = flag_val(&args, "--model-pref") {
        cfg.model_preference = v;
    }
    if let Some(v) = flag_val(&args, "--kubeconfig") {
        cfg.kubeconfig = Some(PathBuf::from(v));
    } else if let Ok(v) = env::var("KUBECONFIG") {
        if !v.trim().is_empty() {
            cfg.kubeconfig = Some(PathBuf::from(v));
        }
    }
    if let Some(v) = flag_val(&args, "--trajectory") {
        cfg.trajectory_path = PathBuf::from(v);
    }

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: failed to initialize runtime: {e}");
            return ExitCode::FAILURE;
        }
    };

    match rt.block_on(run_sregym_session(&cfg)) {
        Ok(receipt) => {
            if let Ok(json) = serde_json::to_string_pretty(&receipt) {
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
