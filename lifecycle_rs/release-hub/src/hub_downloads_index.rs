//! Allowlisted virtual directory index (`/v1/downloads/` and `/v1/downloads/{tool}/`)
//! for FDAI Release Hub. Never performs raw `read_dir` on disk; exposes only
//! allowlisted `ALLOWED_DOWNLOAD_TOOLS` x `ALLOWED_DOWNLOAD_TARGETS` artifacts
//! validated through symlink-safe resolution plus signed verification metadata.

use crate::hub_downloads::{ALLOWED_DOWNLOAD_TARGETS, ALLOWED_DOWNLOAD_TOOLS};
use crate::hub_routes::{build_response, json_resp};
use fdai_http_runtime::axum::http::{header, HeaderMap, StatusCode};
use fdai_http_runtime::axum::response::Response;
use serde_json::{json, Value};

pub(crate) const DOWNLOADS_INDEX_CSS: &str = r#"*, *::before, *::after { box-sizing: border-box; }
:root {
  --bg: #f8fafc;
  --surface: #ffffff;
  --surface-subtle: #f1f5f9;
  --border: #e2e8f0;
  --text: #0f172a;
  --muted: #475569;
  --link: #0f62fe;
  --link-hover: #0043ce;
  --ok-bg: #ecfdf5;
  --ok-fg: #047857;
  --muted-bg: #f1f5f9;
  --muted-fg: #64748b;
  --mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #0b1120;
    --surface: #111827;
    --surface-subtle: #1e293b;
    --border: #273449;
    --text: #f1f5f9;
    --muted: #94a3b8;
    --link: #60a5fa;
    --link-hover: #93c5fd;
    --ok-bg: #064e3b;
    --ok-fg: #6ee7b7;
    --muted-bg: #1e293b;
    --muted-fg: #94a3b8;
  }
}
body {
  margin: 0;
  background: var(--bg);
  color: var(--text);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Noto Sans KR", sans-serif;
  line-height: 1.5;
}
.wrap {
  max-width: 1080px;
  margin: 0 auto;
  padding: 28px 20px 56px;
}
header {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: flex-end;
  gap: 12px;
  margin-bottom: 20px;
}
h1 {
  margin: 0;
  font-size: 1.35rem;
  font-weight: 700;
  letter-spacing: -0.01em;
}
.crumb {
  font-family: var(--mono);
  font-size: 0.9rem;
  color: var(--muted);
  margin-top: 4px;
}
.crumb a {
  color: var(--link);
  text-decoration: none;
}
.crumb a:hover {
  text-decoration: underline;
}
.meta-pills {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 10px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--surface);
  font-size: 0.8rem;
  color: var(--muted);
}
.pill strong {
  color: var(--text);
  font-weight: 600;
}
.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 10px;
  overflow: hidden;
  margin-bottom: 20px;
}
.card-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 12px 16px;
  background: var(--surface-subtle);
  border-bottom: 1px solid var(--border);
  font-size: 0.85rem;
  font-weight: 600;
  color: var(--muted);
}
.table-wrap {
  width: 100%;
  overflow-x: auto;
}
table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.9rem;
}
th, td {
  text-align: left;
  padding: 11px 16px;
  border-bottom: 1px solid var(--border);
  vertical-align: middle;
}
tbody tr:last-child td {
  border-bottom: none;
}
th {
  font-size: 0.78rem;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  color: var(--muted);
  font-weight: 600;
}
tbody tr:hover {
  background: var(--surface-subtle);
}
.name-cell {
  display: flex;
  align-items: center;
  gap: 10px;
  font-weight: 600;
}
.name-cell a {
  color: var(--link);
  text-decoration: none;
  font-family: var(--mono);
  font-size: 0.88rem;
}
.name-cell a:hover {
  color: var(--link-hover);
  text-decoration: underline;
}
.kind {
  display: inline-block;
  min-width: 44px;
  text-align: center;
  padding: 2px 6px;
  border-radius: 5px;
  font-family: var(--mono);
  font-size: 0.72rem;
  font-weight: 600;
  border: 1px solid var(--border);
  background: var(--surface-subtle);
  color: var(--muted);
}
.badge-ok {
  display: inline-block;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 0.75rem;
  font-weight: 600;
  background: var(--ok-bg);
  color: var(--ok-fg);
}
.badge-muted {
  display: inline-block;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 0.75rem;
  font-weight: 600;
  background: var(--muted-bg);
  color: var(--muted-fg);
}
.desc {
  color: var(--muted);
  font-size: 0.84rem;
}
.mono {
  font-family: var(--mono);
  font-size: 0.82rem;
}
.sha {
  font-family: var(--mono);
  font-size: 0.76rem;
  color: var(--muted);
  word-break: break-all;
}
.size {
  font-family: var(--mono);
  font-size: 0.83rem;
  white-space: nowrap;
}
.quick-links {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 4px;
}
.quick-link {
  display: inline-block;
  padding: 1px 7px;
  border-radius: 5px;
  border: 1px solid var(--border);
  font-family: var(--mono);
  font-size: 0.74rem;
  color: var(--link);
  text-decoration: none;
  background: var(--surface);
}
.quick-link:hover {
  background: var(--surface-subtle);
  text-decoration: underline;
}
.dl-btn {
  display: inline-block;
  padding: 5px 11px;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--surface-subtle);
  color: var(--link);
  font-size: 0.8rem;
  font-weight: 600;
  text-decoration: none;
  white-space: nowrap;
}
.dl-btn:hover {
  border-color: var(--link);
  text-decoration: none;
}
footer {
  margin-top: 16px;
  font-size: 0.8rem;
  color: var(--muted);
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 8px;
}
footer a {
  color: var(--link);
  text-decoration: none;
}
footer a:hover {
  text-decoration: underline;
}
"#;

pub(crate) type PublishedRow = (String, String, Option<(String, u64)>);

fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

pub(crate) fn prefers_json(headers: &HeaderMap) -> bool {
    let Some(accept) = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let lower = accept.to_ascii_lowercase();
    if lower.contains("text/html") || lower.contains("application/xhtml+xml") {
        return false;
    }
    lower.contains("application/json")
}

pub(crate) fn artifact_download_filename(tool: &str, target: &str) -> String {
    if let Some(base_target) = target.strip_suffix("-zip") {
        format!("{tool}-{base_target}.zip")
    } else if target.starts_with("windows-") {
        format!("{tool}-{target}.exe")
    } else {
        format!("{tool}-{target}")
    }
}

fn format_human_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.2} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn tool_description(tool: &str) -> &'static str {
    match tool {
        "fdai-console-v4" => "FDAI Console v4 web server binary",
        "fdai-hub" => "FDAI Lifecycle Hub & guided Azure installer CLI",
        "fdaictl" => "FDAI deployment and operations CLI",
        "fdai-log" => "FDAI Azure cloud & infrastructure log analyzer CLI",
        "fdai-log-win" => "Standalone Windows, Active Directory, and Exchange DFIR log analyzer",
        _ => "FDAI Release Hub distribution artifact",
    }
}

fn target_description(target: &str) -> &'static str {
    match target {
        "linux-x86_64" => "Linux x86_64 executable",
        "linux-aarch64" => "Linux ARM64 executable",
        "darwin-aarch64" => "macOS Apple Silicon executable",
        "darwin-x86_64" => "macOS Intel executable",
        "windows-x86_64" => "Windows x86_64 signed executable (.exe)",
        "windows-x86_64-zip" => "Windows x86_64 signed archive package (.zip)",
        _ => "Distribution binary",
    }
}

pub(crate) fn render_root_index_response(
    base_url: &str,
    release_version: &str,
    channel: &str,
    rows: &[PublishedRow],
    headers: &HeaderMap,
    head_only: bool,
) -> Response {
    let mut dir_entries_json: Vec<Value> = Vec::with_capacity(ALLOWED_DOWNLOAD_TOOLS.len());
    let mut total_published_files: usize = 0;
    let mut total_published_bytes: u64 = 0;

    let mut dir_rows_html = String::new();
    for &tool in ALLOWED_DOWNLOAD_TOOLS {
        let mut available_count: usize = 0;
        let mut tool_bytes: u64 = 0;
        let mut quick_links_html = String::new();
        let mut tool_files_json: Vec<Value> = Vec::new();

        for (r_tool, r_target, meta) in rows {
            if r_tool != tool {
                continue;
            }
            if let Some((digest, sz)) = meta {
                available_count += 1;
                tool_bytes = tool_bytes.saturating_add(*sz);
                let fname = artifact_download_filename(r_tool, r_target);
                quick_links_html.push_str(&format!(
                    r#"<a class="quick-link" href="/v1/downloads/{}/{}">{}</a>"#,
                    html_escape(r_tool),
                    html_escape(r_target),
                    html_escape(&fname),
                ));
                tool_files_json.push(json!({
                    "name": fname,
                    "target": r_target,
                    "path": format!("/v1/downloads/{r_tool}/{r_target}"),
                    "download_url": format!("{base_url}/v1/downloads/{r_tool}/{r_target}"),
                    "size_bytes": sz,
                    "sha256": digest,
                }));
            }
        }

        total_published_files += available_count;
        total_published_bytes = total_published_bytes.saturating_add(tool_bytes);

        let badge = if available_count > 0 {
            format!(r#"<span class="badge-ok">{available_count} published</span>"#)
        } else {
            String::from(r#"<span class="badge-muted">0 published</span>"#)
        };
        let size_display = if tool_bytes > 0 {
            format_human_bytes(tool_bytes)
        } else {
            String::from("-")
        };
        let quick_block = if quick_links_html.is_empty() {
            String::new()
        } else {
            format!(r#"<div class="quick-links">{quick_links_html}</div>"#)
        };

        dir_rows_html.push_str(&format!(
            "<tr>\
               <td><div class=\"name-cell\"><span class=\"kind\">DIR</span><a href=\"/v1/downloads/{tool_esc}/\">{tool_esc}/</a></div>{quick_block}</td>\
               <td class=\"desc\">{desc_esc}</td>\
               <td>{badge}</td>\
               <td class=\"size\">{size_esc}</td>\
             </tr>\n",
            tool_esc = html_escape(tool),
            desc_esc = html_escape(tool_description(tool)),
            size_esc = html_escape(&size_display),
        ));

        dir_entries_json.push(json!({
            "name": format!("{tool}/"),
            "tool": tool,
            "type": "directory",
            "description": tool_description(tool),
            "path": format!("/v1/downloads/{tool}/"),
            "url": format!("{base_url}/v1/downloads/{tool}/"),
            "published_count": available_count,
            "total_size_bytes": tool_bytes,
            "files": tool_files_json,
        }));
    }

    let meta_files_json = json!([
        {
            "name": "manifest",
            "type": "file",
            "content_type": "application/json",
            "description": "Ed25519-signed release downloads manifest",
            "path": "/v1/downloads/manifest",
            "url": format!("{base_url}/v1/downloads/manifest"),
        },
        {
            "name": "manifest.sig",
            "type": "file",
            "content_type": "text/plain",
            "description": "Detached Ed25519 signature envelope for manifest",
            "path": "/v1/downloads/manifest.sig",
            "url": format!("{base_url}/v1/downloads/manifest.sig"),
        },
        {
            "name": "checksums.txt",
            "type": "file",
            "content_type": "text/plain",
            "description": "Exact SHA-256 checksums for all published artifacts",
            "path": "/v1/downloads/checksums.txt",
            "url": format!("{base_url}/v1/downloads/checksums.txt"),
        }
    ]);

    if prefers_json(headers) {
        let payload = json!({
            "schema_version": "fdai.release-downloads-index.v1",
            "path": "/v1/downloads/",
            "public_base_url": base_url,
            "release_version": release_version,
            "channel": channel,
            "published_file_count": total_published_files,
            "total_size_bytes": total_published_bytes,
            "directories": dir_entries_json,
            "files": meta_files_json,
        });
        return json_resp(StatusCode::OK, &payload, &[], head_only);
    }

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Index of /v1/downloads/ — FDAI Release Hub</title>
  <link rel="stylesheet" href="/v1/downloads/index.css">
</head>
<body>
  <div class="wrap">
    <header>
      <div>
        <h1>FDAI Release Hub Downloads</h1>
        <div class="crumb">Index of <a href="/v1/downloads/">/v1/downloads/</a></div>
      </div>
      <div class="meta-pills">
        <span class="pill">Release <strong>{ver_esc}</strong></span>
        <span class="pill">Channel <strong>{chan_esc}</strong></span>
        <span class="pill">Published <strong>{total_published_files} files</strong></span>
        <span class="pill">Total <strong>{total_size_esc}</strong></span>
      </div>
    </header>

    <section class="card">
      <div class="card-head">
        <span>Directories (Allowlisted Tools)</span>
        <span class="mono">{tool_count} folders</span>
      </div>
      <div class="table-wrap">
        <table>
          <thead>
            <tr>
              <th>Name</th>
              <th>Description</th>
              <th>Status</th>
              <th>Total Size</th>
            </tr>
          </thead>
          <tbody>
{dir_rows_html}          </tbody>
        </table>
      </div>
    </section>

    <section class="card">
      <div class="card-head">
        <span>Verification &amp; Metadata Files</span>
        <span class="mono">3 files</span>
      </div>
      <div class="table-wrap">
        <table>
          <thead>
            <tr>
              <th>Name</th>
              <th>Description</th>
              <th>Format</th>
              <th>Action</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td><div class="name-cell"><span class="kind">FILE</span><a href="/v1/downloads/manifest">manifest</a></div></td>
              <td class="desc">Ed25519-signed release downloads JSON manifest</td>
              <td class="mono">application/json</td>
              <td><a class="dl-btn" href="/v1/downloads/manifest">Open</a></td>
            </tr>
            <tr>
              <td><div class="name-cell"><span class="kind">FILE</span><a href="/v1/downloads/manifest.sig">manifest.sig</a></div></td>
              <td class="desc">Detached Ed25519 signature envelope</td>
              <td class="mono">text/plain</td>
              <td><a class="dl-btn" href="/v1/downloads/manifest.sig">Open</a></td>
            </tr>
            <tr>
              <td><div class="name-cell"><span class="kind">FILE</span><a href="/v1/downloads/checksums.txt">checksums.txt</a></div></td>
              <td class="desc">Exact SHA-256 checksums for all published binaries</td>
              <td class="mono">text/plain</td>
              <td><a class="dl-btn" href="/v1/downloads/checksums.txt">Open</a></td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <footer>
      <span>Read-only allowlisted index · Verify artifacts via <a href="/v1/downloads/checksums.txt">checksums.txt</a> &amp; <a href="/v1/catalog/public-key">Ed25519 public key</a></span>
      <span>Installers: <a href="/install.sh">install.sh</a> · <a href="/install.ps1">install.ps1</a></span>
    </footer>
  </div>
</body>
</html>
"#,
        ver_esc = html_escape(release_version),
        chan_esc = html_escape(channel),
        total_size_esc = html_escape(&format_human_bytes(total_published_bytes)),
        tool_count = ALLOWED_DOWNLOAD_TOOLS.len(),
    );

    build_response(
        StatusCode::OK,
        "text/html; charset=utf-8",
        html.into_bytes(),
        &[("vary", String::from("Accept"))],
        head_only,
    )
}

pub(crate) fn render_tool_index_response(
    base_url: &str,
    release_version: &str,
    channel: &str,
    tool: &str,
    rows: &[PublishedRow],
    headers: &HeaderMap,
    head_only: bool,
) -> Response {
    let mut files_json: Vec<Value> = Vec::new();
    let mut published_rows_html = String::new();
    let mut unpublished_targets: Vec<&str> = Vec::new();
    let mut published_count: usize = 0;
    let mut total_bytes: u64 = 0;

    for &target in ALLOWED_DOWNLOAD_TARGETS {
        let matched = rows
            .iter()
            .find(|(r_tool, r_target, _)| r_tool == tool && r_target == target);
        let meta = matched.and_then(|(_, _, m)| m.as_ref());
        let fname = artifact_download_filename(tool, target);

        if let Some((digest, sz)) = meta {
            published_count += 1;
            total_bytes = total_bytes.saturating_add(*sz);
            published_rows_html.push_str(&format!(
                "<tr>\
                   <td><div class=\"name-cell\"><span class=\"kind\">FILE</span><a href=\"/v1/downloads/{tool_esc}/{target_esc}\">{fname_esc}</a></div>\
                       <div class=\"desc\">{tdesc_esc} (<span class=\"mono\">{target_esc}</span>)</div></td>\
                   <td class=\"size\">{size_human}<br><span class=\"desc\">{sz} B</span></td>\
                   <td class=\"sha\">{sha_esc}</td>\
                   <td><a class=\"dl-btn\" href=\"/v1/downloads/{tool_esc}/{target_esc}\">Download</a></td>\
                 </tr>\n",
                tool_esc = html_escape(tool),
                target_esc = html_escape(target),
                fname_esc = html_escape(&fname),
                tdesc_esc = html_escape(target_description(target)),
                size_human = html_escape(&format_human_bytes(*sz)),
                sha_esc = html_escape(digest),
            ));
            files_json.push(json!({
                "name": fname,
                "tool": tool,
                "target": target,
                "type": "file",
                "available": true,
                "description": target_description(target),
                "path": format!("/v1/downloads/{tool}/{target}"),
                "download_url": format!("{base_url}/v1/downloads/{tool}/{target}"),
                "size_bytes": sz,
                "sha256": digest,
            }));
        } else if !target.ends_with("-zip") {
            unpublished_targets.push(target);
            files_json.push(json!({
                "name": fname,
                "tool": tool,
                "target": target,
                "type": "file",
                "available": false,
                "description": target_description(target),
                "path": format!("/v1/downloads/{tool}/{target}"),
                "download_url": format!("{base_url}/v1/downloads/{tool}/{target}"),
                "size_bytes": Value::Null,
                "sha256": Value::Null,
            }));
        }
    }

    if prefers_json(headers) {
        let payload = json!({
            "schema_version": "fdai.release-downloads-index.v1",
            "path": format!("/v1/downloads/{tool}/"),
            "parent": "/v1/downloads/",
            "public_base_url": base_url,
            "release_version": release_version,
            "channel": channel,
            "tool": tool,
            "description": tool_description(tool),
            "published_file_count": published_count,
            "total_size_bytes": total_bytes,
            "files": files_json,
        });
        return json_resp(StatusCode::OK, &payload, &[], head_only);
    }

    let empty_row = if published_count == 0 {
        String::from(
            "<tr><td colspan=\"4\" class=\"desc\">No prebuilt binaries are currently published in this directory.</td></tr>\n",
        )
    } else {
        String::new()
    };

    let unpublished_note = if unpublished_targets.is_empty() {
        String::new()
    } else {
        let list = unpublished_targets.join(", ");
        format!(
            r#"<div class="card"><div class="card-head"><span>Not Yet Published Targets</span><span class="mono">{}</span></div></div>"#,
            html_escape(&list)
        )
    };

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Index of /v1/downloads/{tool_esc}/ — FDAI Release Hub</title>
  <link rel="stylesheet" href="/v1/downloads/index.css">
</head>
<body>
  <div class="wrap">
    <header>
      <div>
        <h1>{tool_esc}/</h1>
        <div class="crumb">Index of <a href="/v1/downloads/">/v1/downloads/</a>{tool_esc}/</div>
      </div>
      <div class="meta-pills">
        <span class="pill">Release <strong>{ver_esc}</strong></span>
        <span class="pill">Channel <strong>{chan_esc}</strong></span>
        <span class="pill">Published <strong>{published_count} files</strong></span>
        <span class="pill">Total <strong>{total_size_esc}</strong></span>
      </div>
    </header>

    <section class="card">
      <div class="card-head">
        <span>{desc_esc}</span>
        <span class="mono">/v1/downloads/{tool_esc}/</span>
      </div>
      <div class="table-wrap">
        <table>
          <thead>
            <tr>
              <th>File</th>
              <th>Size</th>
              <th>SHA-256</th>
              <th>Action</th>
            </tr>
          </thead>
          <tbody>
            <tr>
              <td colspan="4"><div class="name-cell"><span class="kind">UP</span><a href="/v1/downloads/">../ (Parent Directory)</a></div></td>
            </tr>
{published_rows_html}{empty_row}          </tbody>
        </table>
      </div>
    </section>

    {unpublished_note}

    <footer>
      <span>Verify downloaded files against <a href="/v1/downloads/checksums.txt">checksums.txt</a></span>
      <span><a href="/v1/downloads/">Back to /v1/downloads/</a> · <a href="/v1/downloads/manifest">manifest</a></span>
    </footer>
  </div>
</body>
</html>
"#,
        tool_esc = html_escape(tool),
        ver_esc = html_escape(release_version),
        chan_esc = html_escape(channel),
        desc_esc = html_escape(tool_description(tool)),
        total_size_esc = html_escape(&format_human_bytes(total_bytes)),
    );

    build_response(
        StatusCode::OK,
        "text/html; charset=utf-8",
        html.into_bytes(),
        &[("vary", String::from("Accept"))],
        head_only,
    )
}
