//! Refined terminal presentation, ANSI color palette, East-Asian-width-safe box drawing,
//! and interactive step/disclaimer helpers for `fdai-log-win`.
//!
//! Automatically disables ANSI colors when stdout/stderr is not a TTY or `NO_COLOR` is set,
//! and uses zero `unsafe` code (`#![forbid(unsafe_code)]`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::io::{self, IsTerminal};
use std::path::Path;
use std::sync::Once;

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::model::{BreachVerdict, Severity};

/// Reference-only disclaimer shown in CLI, Excel summary, and Markdown reports (Korean).
pub const DISCLAIMER_KO: &str = "본 분석 결과는 자동 로그 진단 기반의 참고용 자료입니다. 최종 침해 여부 판단과 격리·차단 조치는 원본 로그·추가 증거 및 보안 담당자 검토를 거쳐 결정하세요.";

/// Reference-only disclaimer shown in CLI, Excel summary, and Markdown reports (English).
pub const DISCLAIMER_EN: &str = "These results are an automated preliminary diagnostic reference. Confirm final intrusion conclusions and containment actions with original logs, corroborating evidence, and security analyst review.";

/// Short CLI footer notice (Korean).
pub const DISCLAIMER_SHORT_KO: &str = "참고용 결과: 자동 분석 결과이므로 최종 판단 전 원본 로그와 함께 확인하세요.";

/// Short CLI footer notice (English).
pub const DISCLAIMER_SHORT_EN: &str = "Reference only: verify automated findings against raw logs before final decisions.";

static CONSOLE_INIT: Once = Once::new();

/// Best-effort, `#![forbid(unsafe_code)]` Windows console initialization:
/// switches the attached console code page to UTF-8 and enables Virtual Terminal processing
/// on legacy `conhost.exe` so ANSI colors and rounded box borders render cleanly.
pub fn init_console() {
    CONSOLE_INIT.call_once(|| {
        #[cfg(windows)]
        {
            if io::stderr().is_terminal() {
                use std::process::{Command, Stdio};
                let _ = Command::new("chcp.com")
                    .arg("65001")
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let has_modern_term = std::env::var_os("WT_SESSION").is_some()
                    || std::env::var_os("TERM_PROGRAM").is_some()
                    || std::env::var_os("ConEmuANSI").is_some();
                if !has_modern_term {
                    // `cmd.exe /C ""` prints nothing and enables VT100 processing on Win10+ conhost.
                    let _ = Command::new("cmd.exe").args(["/C", ""]).status();
                }
            }
        }
    });
}

/// Detect whether ANSI styling should be emitted to interactive terminal output.
#[must_use]
pub fn should_use_color() -> bool {
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    if let Ok(v) = std::env::var("FORCE_COLOR") {
        if !v.is_empty() && v != "0" {
            return true;
        }
    }
    if let Ok(v) = std::env::var("CLICOLOR_FORCE") {
        if !v.is_empty() && v != "0" {
            return true;
        }
    }
    io::stderr().is_terminal()
}

/// Harmonious 256-color executive console palette with clean plain-text fallback.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub color: bool,
}

impl Palette {
    #[must_use]
    pub fn auto() -> Self {
        init_console();
        Self {
            color: should_use_color(),
        }
    }

    #[must_use]
    pub const fn new(color: bool) -> Self {
        Self { color }
    }

    #[must_use]
    pub fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_string()
        }
    }

    #[must_use]
    pub fn border(&self, text: &str) -> String {
        self.paint("38;5;67", text)
    }

    #[must_use]
    pub fn title(&self, text: &str) -> String {
        self.paint("1;38;5;81", text)
    }

    #[must_use]
    pub fn version(&self, text: &str) -> String {
        self.paint("38;5;147", text)
    }

    #[must_use]
    pub fn subtitle(&self, text: &str) -> String {
        self.paint("38;5;250", text)
    }

    #[must_use]
    pub fn step(&self, text: &str) -> String {
        self.paint("1;38;5;75", text)
    }

    #[must_use]
    pub fn accent(&self, text: &str) -> String {
        self.paint("38;5;117", text)
    }

    #[must_use]
    pub fn prompt(&self, text: &str) -> String {
        self.paint("1;38;5;81", text)
    }

    #[must_use]
    pub fn bold(&self, text: &str) -> String {
        self.paint("1;38;5;255", text)
    }

    #[must_use]
    pub fn muted(&self, text: &str) -> String {
        self.paint("38;5;245", text)
    }

    #[must_use]
    pub fn notice(&self, text: &str) -> String {
        self.paint("38;5;215", text)
    }

    #[must_use]
    pub fn ok(&self, text: &str) -> String {
        self.paint("1;38;5;78", text)
    }

    #[must_use]
    pub fn crit(&self, text: &str) -> String {
        self.paint("1;38;5;203", text)
    }

    #[must_use]
    pub fn high(&self, text: &str) -> String {
        self.paint("1;38;5;208", text)
    }

    #[must_use]
    pub fn med(&self, text: &str) -> String {
        self.paint("1;38;5;221", text)
    }

    #[must_use]
    pub fn low(&self, text: &str) -> String {
        self.paint("38;5;110", text)
    }

    #[must_use]
    pub fn badge_verdict(&self, verdict: BreachVerdict, loc: WorkbookLocale) -> String {
        let label = verdict.label(loc);
        if !self.color {
            return label.to_string();
        }
        match verdict {
            BreachVerdict::LikelyCompromised => self.paint("1;97;48;5;160", &format!(" {label} ")),
            BreachVerdict::HighRiskIndicators => self.paint("1;38;5;208", label),
            BreachVerdict::SuspiciousActivity => self.paint("1;38;5;221", label),
            BreachVerdict::NoMajorIndicators => self.paint("1;38;5;78", label),
            BreachVerdict::InsufficientEvidence => self.paint("1;38;5;221", label),
        }
    }

    #[must_use]
    pub fn severity_tag(&self, sev: Severity) -> String {
        let raw = format!("{:<8}", sev.as_str().to_ascii_uppercase());
        match sev {
            Severity::Critical => self.crit(&raw),
            Severity::High => self.high(&raw),
            Severity::Medium => self.med(&raw),
            Severity::Low => self.low(&raw),
        }
    }

    /// Rounded box top border of inner display width `inner`.
    #[must_use]
    pub fn box_top(&self, inner: usize) -> String {
        self.border(&format!("╭{}╮", "─".repeat(inner)))
    }

    /// Rounded box horizontal divider of inner display width `inner`.
    #[must_use]
    pub fn box_divider(&self, inner: usize) -> String {
        self.border(&format!("├{}┤", "─".repeat(inner)))
    }

    /// Rounded box bottom border of inner display width `inner`.
    #[must_use]
    pub fn box_bottom(&self, inner: usize) -> String {
        self.border(&format!("╰{}╯", "─".repeat(inner)))
    }

    /// One line inside a rounded box, padded accurately across ANSI escapes and Hangul/CJK chars.
    #[must_use]
    pub fn box_row(&self, inner: usize, content: &str) -> String {
        let w = display_width(content);
        let pad = inner.saturating_sub(w);
        format!(
            "{}{content}{}{}",
            self.border("│"),
            " ".repeat(pad),
            self.border("│")
        )
    }

    /// Render the startup banner and concise reference-only notice.
    #[must_use]
    pub fn render_startup_banner(&self, version: &str) -> String {
        const INNER: usize = 76;
        let left_title = format!("  {}", self.title("FDAI On-Premises 보안 로그 분석기"));
        let right_ver = format!("{}  ", self.version(&format!("fdai-log-win v{version}")));
        let gap = INNER.saturating_sub(display_width(&left_title) + display_width(&right_ver));
        let line1 = format!("{left_title}{}{right_ver}", " ".repeat(gap));
        let line2 = format!(
            "  {}",
            self.subtitle("오프라인 · 읽기전용 · 외부 전송 없음 · Windows · AD · Exchange · IIS")
        );
        let mut out = String::new();
        out.push('\n');
        out.push_str(&self.box_top(INNER));
        out.push('\n');
        out.push_str(&self.box_row(INNER, &line1));
        out.push('\n');
        out.push_str(&self.box_row(INNER, &line2));
        out.push('\n');
        out.push_str(&self.box_bottom(INNER));
        out.push('\n');
        out.push_str(&format!(
            "  {} {}\n",
            self.notice("ⓘ 참고용 안내:"),
            self.muted("본 분석 결과는 1차 침해 진단 참고 자료이며, 최종 판단은 원본 로그·추가 증거와 함께 확인하세요.")
        ));
        out
    }

    /// Render a sleek Unicode block progress bar with ANSI styling when enabled.
    #[must_use]
    pub fn render_progress_bar(&self, current: usize, total: usize) -> String {
        let pct = if total > 0 {
            (current as f64 * 100.0) / (total as f64)
        } else {
            100.0
        };
        let count_str = format!("[{:>3}/{:<3}]", current, total);
        self.render_percent_bar(pct, &count_str)
    }

    /// Render a progress bar for an explicit percentage `0.0..=100.0` with a custom bracket label.
    #[must_use]
    pub fn render_percent_bar(&self, pct: f64, label: &str) -> String {
        let clamped = pct.clamp(0.0, 100.0);
        let width = 20usize;
        let filled = ((clamped / 100.0) * width as f64).round().clamp(0.0, width as f64) as usize;
        let empty = width.saturating_sub(filled);
        let bar = if self.color {
            format!(
                "{}{}",
                self.paint("38;5;45", &"█".repeat(filled)),
                self.paint("38;5;238", &"░".repeat(empty))
            )
        } else {
            format!("{}{}", "#".repeat(filled), ".".repeat(empty))
        };
        let pct_str = format!("{:>5.1}%", clamped);
        if self.color {
            format!("{} {} {}", self.muted(label), self.bold(&pct_str), bar)
        } else {
            format!("{label} ({pct_str}) [{bar}]")
        }
    }
}

/// Compute approximate monospace display width, ignoring ANSI CSI escape sequences and
/// counting Hangul / CJK / Fullwidth scalars as width 2.
#[must_use]
pub fn display_width(s: &str) -> usize {
    let mut width = 0usize;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for esc in chars.by_ref() {
                if ('@'..='~').contains(&esc) {
                    break;
                }
            }
            continue;
        }
        width += char_display_width(ch);
    }
    width
}

fn char_display_width(ch: char) -> usize {
    let c = ch as u32;
    let wide = matches!(
        c,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
    );
    if wide { 2 } else { 1 }
}

/// Format byte sizes cleanly (`412 B`, `18.4 KB`, `14.2 MB`, `1.25 GB`).
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

/// Format a comma-grouped unsigned integer (`304,541`) for readable terminal KPIs.
#[must_use]
pub fn format_u64_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().enumerate() {
        if idx > 0 && (s.len() - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Open a generated report file with the OS default application (Excel on Windows).
pub fn open_file_in_os(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::process::Command;
        let path_str = path.to_string_lossy().to_string();
        Command::new("cmd.exe")
            .args(["/C", "start", "", &path_str])
            .spawn()
            .map_err(|e| format!("failed to launch Excel/default viewer: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        use std::process::Command;
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("failed to launch default viewer: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_width_handles_ansi_and_korean() {
        let p = Palette::new(true);
        let styled = p.title("FDAI 보안 로그");
        // "FDAI " (5) + "보안" (4) + " " (1) + "로그" (4) = 14
        assert_eq!(display_width(&styled), 14);
        assert_eq!(display_width("hello"), 5);
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_u64_commas(304541), "304,541");
    }

    #[test]
    fn startup_banner_has_aligned_box_rows_and_no_rust_jargon() {
        for ver in [env!("CARGO_PKG_VERSION"), "0.1.0", "0.1.12", "1.23.456"] {
            let plain = Palette::new(false).render_startup_banner(ver);
            assert!(!plain.contains("Pure-Rust"));
            assert!(!plain.contains("Rust"));
            assert!(plain.contains("참고용"));
            assert!(plain.contains(&format!("fdai-log-win v{ver}")));
            for line in plain.lines() {
                if line.starts_with('╭') || line.starts_with('│') || line.starts_with('╰') {
                    assert_eq!(display_width(line), 78, "misaligned box line ({ver}): {line}");
                }
            }
        }
    }
}
