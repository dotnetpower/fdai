//! Lightweight offline HTML usage guide generator for `fdai-log-win manual`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::fs;
use std::path::Path;

use fdai_contracts::xlsx_workbook::WorkbookLocale;

// fdai-ignore: fdai-ql/client-csp-unsafe-directive reason=fixed page with an inline style, no script may run
const MANUAL_CSP: &str = "default-src 'none'; style-src 'unsafe-inline';";

/// Write the standalone offline usage guide HTML to `path` and return bytes written.
pub fn write_manual_html(path: &Path, loc: WorkbookLocale) -> Result<usize, String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create manual directory `{}`: {e}", parent.display()))?;
        }
    }
    let html = render_manual_html(loc);
    fs::write(path, html.as_bytes())
        .map_err(|e| format!("failed to write manual `{}`: {e}", path.display()))?;
    Ok(html.len())
}

/// Render a concise, self-contained HTML usage guide for `fdai-log-win`.
#[must_use]
pub fn render_manual_html(loc: WorkbookLocale) -> String {
    let ver = env!("CARGO_PKG_VERSION");
    let build_date = env!("FDAI_MANUAL_BUILD_DATE");
    let (lang, title, subtitle, quickstart, options_hdr, formats_hdr, privacy_hdr, privacy_body) =
        match loc {
            WorkbookLocale::Ko => (
                "ko",
                "FDAI 오프라인 로그 분석기 사용 가이드",
                "Windows 이벤트 로그(.evtx) · Active Directory · Exchange · IIS · Entra ID 읽기 전용 오프라인 분석 도구",
                "빠른 시작",
                "주요 CLI 옵션",
                "지원 로그 형식",
                "읽기 전용 및 개인정보 보호",
                "fdai-log-win은 원본 로그 파일을 읽기 전용으로만 열며 외부 네트워크 전송이나 시스템 변경을 수행하지 않습니다. 필요 시 --mask-pii 옵션으로 IP·계정·호스트명을 가명화할 수 있습니다.",
            ),
            WorkbookLocale::En => (
                "en",
                "FDAI Offline Log Analytics CLI User Guide",
                "Read-only offline analyzer for Windows Event Logs (.evtx), Active Directory, Exchange, IIS, and Entra ID exports",
                "Quick Start",
                "Key CLI Options",
                "Supported Log Formats",
                "Read-Only & Privacy Guarantees",
                "fdai-log-win opens source log files strictly in read-only mode without outbound network transfers or host modifications. Use --mask-pii to pseudonymize IPs, accounts, and hostnames.",
            ),
        };

    format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="{MANUAL_CSP}">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} (v{ver})</title>
<style>
body{{font-family:system-ui,-apple-system,Segoe UI,sans-serif;max-width:860px;margin:32px auto;padding:0 20px;color:#1e293b;line-height:1.6}}
h1{{margin-bottom:4px;color:#0f172a}}
.meta{{color:#64748b;font-size:0.9rem;margin-bottom:24px}}
section{{border:1px solid #e2e8f0;border-radius:10px;padding:18px 20px;margin-bottom:18px;background:#fff}}
pre{{background:#0f172a;color:#e2e8f0;padding:12px 14px;border-radius:8px;overflow-x:auto}}
code{{font-family:ui-monospace,Consolas,monospace;font-size:0.92em}}
ul{{margin:8px 0 0 18px}}
</style>
</head>
<body>
<h1>{title}</h1>
<div class="meta">Version {ver} · Build {build_date} · {subtitle}</div>
<section>
<h2>{quickstart}</h2>
<pre><code>fdai-log-win.exe
fdai-log-win.exe analyze C:\Logs\ --report-xlsx report.xlsx --report-html report.html</code></pre>
</section>
<section>
<h2>{options_hdr}</h2>
<ul>
<li><code>--report-xlsx &lt;file.xlsx&gt;</code>: Export Excel summary workbook</li>
<li><code>--report-html &lt;file.html&gt;</code>: Export standalone HTML report</li>
<li><code>--report-json &lt;file.json&gt;</code>: Export machine-readable JSON report</li>
<li><code>--mask-pii &lt;all|ip|account|none&gt;</code>: Pseudonymize sensitive identifiers</li>
<li><code>--from / --to</code>: Restrict analysis to an ISO-8601 date window</li>
<li><code>--non-interactive</code>: Run unattended in batch pipelines</li>
</ul>
</section>
<section>
<h2>{formats_hdr}</h2>
<ul>
<li>Windows Event Log binary (<code>.evtx</code>) and XML exports</li>
<li>Entra ID Sign-in / Audit JSON, JSONL, and CSV exports</li>
<li>IIS W3C, HTTPERR, and Exchange access/audit logs</li>
<li>Compressed <code>.zip</code>, <code>.gz</code>, and <code>.tar.gz</code> log archives (streaming)</li>
</ul>
</section>
<section>
<h2>{privacy_hdr}</h2>
<p>{privacy_body}</p>
</section>
</body>
</html>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_renders_clean_bilingual_html() {
        for loc in [WorkbookLocale::Ko, WorkbookLocale::En] {
            let html = render_manual_html(loc);
            assert!(html.contains("<!DOCTYPE html>"));
            assert!(html.contains("Content-Security-Policy"));
            assert!(html.contains("fdai-log-win.exe"));
        }
    }
}
