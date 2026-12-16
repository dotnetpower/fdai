#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::io::{self, IsTerminal, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let interactive_zero_args = args.is_empty() && io::stdin().is_terminal();

    let result = catch_unwind(AssertUnwindSafe(|| fdai_log_win::run_cli(&args)));
    match result {
        Ok(Ok(())) => {
            if interactive_zero_args {
                pause_before_exit();
            }
            ExitCode::SUCCESS
        }
        Ok(Err(err)) => {
            eprintln!("\n[fdai-log-win] 안내/오류: {err}");
            if interactive_zero_args {
                pause_before_exit();
            }
            ExitCode::from(2)
        }
        Err(_) => {
            eprintln!(
                "\n[fdai-log-win] 예기치 못한 내부 예외가 발생했으나 안전하게 복구되었습니다. 입력 파일 또는 권한 상태를 확인해 주세요."
            );
            if interactive_zero_args {
                pause_before_exit();
            }
            ExitCode::from(2)
        }
    }
}

fn pause_before_exit() {
    let mut stderr = io::stderr();
    let _ = write!(stderr, "\nEnter 키를 누르면 창을 닫습니다...");
    let _ = stderr.flush();
    let mut buf = String::new();
    let _ = io::stdin().read_line(&mut buf);
}
