#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::io::{self, IsTerminal, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

fn main() -> ExitCode {
    fdai_log_win::cli_ui::init_console();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let interactive_zero_args = args.is_empty() && io::stdin().is_terminal();
    let ui = fdai_log_win::cli_ui::Palette::auto();

    let result = catch_unwind(AssertUnwindSafe(|| fdai_log_win::run_cli(&args)));
    match result {
        Ok(Ok(())) => {
            if interactive_zero_args {
                pause_before_exit(&ui);
            }
            ExitCode::SUCCESS
        }
        Ok(Err(err)) => {
            eprintln!("\n{} {err}", ui.crit("[안내/오류]"));
            if interactive_zero_args {
                pause_before_exit(&ui);
            }
            ExitCode::from(2)
        }
        Err(_) => {
            eprintln!(
                "\n{} 예기치 못한 내부 예외가 발생했으나 안전하게 복구되었습니다. 입력 파일 또는 권한 상태를 확인해 주세요.",
                ui.crit("[안전 복구]")
            );
            if interactive_zero_args {
                pause_before_exit(&ui);
            }
            ExitCode::from(2)
        }
    }
}

fn pause_before_exit(ui: &fdai_log_win::cli_ui::Palette) {
    let mut stderr = io::stderr();
    let _ = write!(stderr, "\n{}", ui.muted("Enter 키를 누르면 창을 닫습니다..."));
    let _ = stderr.flush();
    let mut buf = String::new();
    let _ = io::stdin().read_line(&mut buf);
}
