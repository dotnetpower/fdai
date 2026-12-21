//! Embed Windows PE VERSIONINFO metadata (FileVersion / ProductVersion) from
//! `CARGO_PKG_VERSION` when cross-compiling or natively building for Windows.
//! Gracefully no-ops on non-Windows targets or when a Windows resource compiler
//! is unavailable so builds never break in minimal environments.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn compute_build_date_kst() -> String {
    if let Ok(override_date) = env::var("FDAI_MANUAL_BUILD_DATE") {
        let trimmed = override_date.trim();
        if trimmed.len() == 10 && trimmed.as_bytes()[4] == b'-' && trimmed.as_bytes()[7] == b'-' {
            return trimmed.to_string();
        }
    }
    let secs = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        });
    // Convert UTC seconds to KST (+09:00) calendar date using Howard Hinnant's civil_from_days.
    let kst_secs = secs.saturating_add(9 * 3600);
    let days = kst_secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-env-changed=FDAI_MANUAL_BUILD_DATE");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rustc-env=FDAI_MANUAL_BUILD_DATE={}", compute_build_date_kst());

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
    let manifest_path = out_dir.join("fdai_log_win.manifest");
    let icon_path = out_dir.join("fdai_log_win.ico");
    let obj_path = out_dir.join("fdai_log_win_version.o");

    if fs::write(&icon_path, build_minimal_app_ico()).is_err() {
        return;
    }

    let manifest_contents = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{major}.{minor}.{patch}.{build_num}" processorArchitecture="*" name="FDAI.LogWin.CLI" type="win32"/>
  <description>FDAI Offline Log Analytics CLI</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}"/>
      <supportedOS Id="{{1f676c76-80e1-4239-95bb-83d0f6d0da78}}"/>
      <supportedOS Id="{{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}}"/>
      <supportedOS Id="{{35138b9a-5d96-4fbd-8e2d-a2440225f93a}}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
</assembly>
"#
    );

    if fs::write(&manifest_path, manifest_contents).is_err() {
        return;
    }

    let rc_contents = format!(
        r#"1 ICON "fdai_log_win.ico"
1 24 "fdai_log_win.manifest"

1 VERSIONINFO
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
            VALUE "CompanyName", "FDAI Contributors\0"
            VALUE "FileDescription", "FDAI Offline Log Analytics CLI\0"
            VALUE "FileVersion", "{pkg_version}.0\0"
            VALUE "InternalName", "fdai-log-win.exe\0"
            VALUE "LegalCopyright", "Copyright (c) FDAI Contributors. Apache-2.0.\0"
            VALUE "OriginalFilename", "fdai-log-win.exe\0"
            VALUE "ProductName", "FDAI Log Analytics\0"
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
    if target_env == "gnu" {
        // Emit modern Windows 6.0+ console subsystem and standard DEP/ASLR PE security flags.
        println!("cargo:rustc-link-arg-bin=fdai-log-win=-Wl,--subsystem,console:6.0");
        println!("cargo:rustc-link-arg-bin=fdai-log-win=-Wl,--nxcompat");
        println!("cargo:rustc-link-arg-bin=fdai-log-win=-Wl,--dynamicbase");
        println!("cargo:rustc-link-arg-bin=fdai-log-win=-Wl,--high-entropy-va");
        let windres_candidates = ["x86_64-w64-mingw32-windres", "windres"];
        for tool in windres_candidates {
            let status = Command::new(tool)
                .current_dir(&out_dir)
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
        return;
    }

    if target_env == "msvc" {
        let res_path = out_dir.join("fdai_log_win_version.res");
        let mut rc_candidates: Vec<PathBuf> = vec![
            PathBuf::from("rc.exe"),
            PathBuf::from("rc"),
            PathBuf::from("llvm-rc.exe"),
            PathBuf::from("llvm-rc"),
        ];
        if let Some(sdk_rc) = discover_windows_kit_rc() {
            rc_candidates.insert(0, sdk_rc);
        }
        for tool in rc_candidates {
            let status = Command::new(&tool)
                .current_dir(&out_dir)
                .arg("/nologo")
                .arg("/fo")
                .arg(&res_path)
                .arg(&rc_path)
                .status();
            if let Ok(exit) = status {
                if exit.success() && res_path.exists() {
                    println!("cargo:rustc-link-arg-bin=fdai-log-win={}", res_path.display());
                    return;
                }
            }
        }
    }
}

fn discover_windows_kit_rc() -> Option<PathBuf> {
    let program_files_x86 = env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    let kits_bin = program_files_x86.join("Windows Kits").join("10").join("bin");
    let entries = fs::read_dir(kits_bin).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    versions.reverse();
    for version_dir in versions {
        for arch in ["x64", "arm64", "x86"] {
            let candidate = version_dir.join(arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Generate a standard 32x32 32-bit BGRA Windows `.ico` image (blue rounded badge with analytics bars).
fn build_minimal_app_ico() -> Vec<u8> {
    const W: usize = 32;
    const H: usize = 32;
    let dib_header_size: u32 = 40;
    let pixel_bytes: usize = W * H * 4;
    let mask_bytes: usize = (W / 8) * H; // 4 bytes/row * 32 rows = 128 bytes
    let image_size: u32 = dib_header_size + (pixel_bytes + mask_bytes) as u32;

    let mut out = Vec::with_capacity(22 + image_size as usize);
    // ICONDIR (6 bytes)
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = ICO
    out.extend_from_slice(&1u16.to_le_bytes()); // count = 1
    // ICONDIRENTRY (16 bytes)
    out.push(W as u8);
    out.push(H as u8);
    out.push(0); // color count
    out.push(0); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bpp
    out.extend_from_slice(&image_size.to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes()); // image offset
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&dib_header_size.to_le_bytes());
    out.extend_from_slice(&(W as i32).to_le_bytes());
    out.extend_from_slice(&((H * 2) as i32).to_le_bytes()); // doubled height for XOR+AND
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bitcount
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&((pixel_bytes + mask_bytes) as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up 32x32 BGRA pixels
    for y_rev in 0..H {
        let y = H - 1 - y_rev;
        for x in 0..W {
            let in_badge = x >= 2 && x < 30 && y >= 2 && y < 30
                && !((x == 2 || x == 29) && (y == 2 || y == 29));
            let is_bar = (x >= 7 && x <= 10 && y >= 16 && y <= 24)
                || (x >= 14 && x <= 17 && y >= 11 && y <= 24)
                || (x >= 21 && x <= 24 && y >= 7 && y <= 24);
            let px: [u8; 4] = if is_bar {
                [0xFF, 0xFF, 0xFF, 0xFF] // white analytics bars
            } else if in_badge {
                [0xB8, 0x5B, 0x1D, 0xFF] // #1D5BB8 blue background (BGRA)
            } else {
                [0x00, 0x00, 0x00, 0x00]
            };
            out.extend_from_slice(&px);
        }
    }
    // AND mask (all opaque where alpha > 0, transparent outside)
    for y_rev in 0..H {
        let y = H - 1 - y_rev;
        for byte_idx in 0..(W / 8) {
            let mut bits = 0u8;
            for bit in 0..8 {
                let x = byte_idx * 8 + bit;
                let in_badge = x >= 2 && x < 30 && y >= 2 && y < 30
                    && !((x == 2 || x == 29) && (y == 2 || y == 29));
                if !in_badge {
                    bits |= 1 << (7 - bit);
                }
            }
            out.push(bits);
        }
    }
    out
}
