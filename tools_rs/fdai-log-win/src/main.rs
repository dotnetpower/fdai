#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match fdai_log_win::run_cli(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("fdai-log-win error: {err}");
            ExitCode::from(2)
        }
    }
}
