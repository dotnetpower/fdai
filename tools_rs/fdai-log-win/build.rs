//! Embed Windows PE VERSIONINFO metadata (FileVersion / ProductVersion) from
//! `CARGO_PKG_VERSION` when cross-compiling or natively building for Windows.
//! Gracefully no-ops on non-Windows targets or when a Windows resource compiler
//! is unavailable so builds never break in minimal environments.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let pkg_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| String::from("0.1.0"));
    let mut parts = pkg_version
        .split('.')
        .map(|part| part.parse::<u16>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    let build_num: u16 = 0;

    let out_dir = match env::var("OUT_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => return,
    };

    let rc_path = out_dir.join("fdai_log_win_version.rc");
    let obj_path = out_dir.join("fdai_log_win_version.o");

    let rc_contents = format!(
        r#"1 VERSIONINFO
FILEVERSION {major},{minor},{patch},{build_num}
PRODUCTVERSION {major},{minor},{patch},{build_num}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "FDAI\0"
            VALUE "FileDescription", "FDAI On-Premises Windows/AD/Exchange DFIR Log Analyzer\0"
            VALUE "FileVersion", "{pkg_version}.0\0"
            VALUE "InternalName", "fdai-log-win.exe\0"
            VALUE "OriginalFilename", "fdai-log-win.exe\0"
            VALUE "ProductName", "FDAI On-Premises Security Log Analyzer\0"
            VALUE "ProductVersion", "{pkg_version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    if fs::write(&rc_path, rc_contents).is_err() {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env != "gnu" {
        return;
    }

    let windres_candidates = ["x86_64-w64-mingw32-windres", "windres"];
    for tool in windres_candidates {
        let status = Command::new(tool)
            .arg(&rc_path)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&obj_path)
            .status();
        if let Ok(exit) = status {
            if exit.success() && obj_path.exists() {
                println!("cargo:rustc-link-arg-bin=fdai-log-win={}", obj_path.display());
                return;
            }
        }
    }
}
