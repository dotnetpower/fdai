//! Allowlisted classic FTP-style virtual directory index (`/v1/downloads/` and
//! `/v1/downloads/{tool}/`) for FDAI Release Hub. Never performs raw `read_dir` on disk;
//! exposes only allowlisted `ALLOWED_DOWNLOAD_TOOLS` x `ALLOWED_DOWNLOAD_TARGETS` artifacts
//! validated through symlink-safe resolution plus signed verification metadata.

use crate::hub_downloads::{ALLOWED_DOWNLOAD_TARGETS, ALLOWED_DOWNLOAD_TOOLS};
use crate::hub_routes::{build_response, json_resp};
use crate::hub_state::format_unix_rfc3339;
use fdai_http_runtime::axum::http::{header, HeaderMap, StatusCode};
use fdai_http_runtime::axum::response::Response;
use serde_json::{json, Value};

pub(crate) const DOWNLOADS_INDEX_CSS: &str = r#"body {
  background: #ffffff;
  color: #000000;
  margin: 16px 20px;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
}
h1 {
  font-size: 2rem;
  font-weight: 700;
  margin: 0 0 18px 0;
}
pre {
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", "Courier New", monospace;
  font-size: 14px;
  line-height: 1.38;
  margin: 0;
}
hr {
  border: 0;
  border-top: 1px solid #999999;
  margin: 6px 0;
}
a {
  color: #0000ee;
  text-decoration: underline;
}
a:visited {
  color: #551a8b;
}
"#;

#[derive(Clone, Debug)]
pub(crate) struct PublishedBinary {
    pub(crate) tool: String,
    pub(crate) target: String,
    pub(crate) version: Option<String>,
    pub(crate) sha256: Option<String>,
    pub(crate) size_bytes: Option<u64>,
    pub(crate) mtime_secs: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RootMetaSizes {
    pub(crate) checksums_bytes: u64,
    pub(crate) manifest_bytes: u64,
    pub(crate) manifest_sig_bytes: u64,
    pub(crate) updated_unix_secs: u64,
}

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

pub(crate) fn artifact_download_filename(
    tool: &str,
    target: &str,
    version: Option<&str>,
) -> String {
    let prefix = match version {
        Some(v) if !v.is_empty() => format!("{tool}-{v}"),
        _ => tool.to_string(),
    };
    if let Some(base_target) = target.strip_suffix("-zip") {
        format!("{prefix}-{base_target}.zip")
    } else if target.starts_with("windows-") {
        format!("{prefix}-{target}.exe")
    } else {
        format!("{prefix}-{target}")
    }
}

pub(crate) fn format_ftp_mtime(unix_secs: u64) -> String {
    if unix_secs == 0 {
        return String::from("                ");
    }
    let rfc = format_unix_rfc3339(unix_secs);
    // "YYYY-MM-DDTHH:MM:SSZ" -> "YYYY-MM-DD HH:MM"
    if rfc.len() >= 16 {
        format!("{} {}", &rfc[0..10], &rfc[11..16])
    } else {
        rfc
    }
}

pub(crate) fn format_ftp_size(bytes: u64) -> String {
    const K: f64 = 1024.0;
    const M: f64 = 1024.0 * 1024.0;
    const G: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= G {
        let v = b / G;
        if v < 10.0 {
            format!("{v:.1}G")
        } else {
            format!("{v:.0}G")
        }
    } else if b >= M {
        let v = b / M;
        if v < 10.0 {
            format!("{v:.1}M")
        } else {
            format!("{v:.0}M")
        }
    } else if b >= K {
        let v = b / K;
        if v < 10.0 {
            format!("{v:.1}K")
        } else {
            format!("{v:.0}K")
        }
    } else {
        bytes.to_string()
    }
}

fn format_ftp_row(
    href: &str,
    label: &str,
    mtime_col: &str,
    size_col: &str,
    name_width: usize,
) -> String {
    let pad = name_width.saturating_sub(label.chars().count()) + 2;
    let spaces = " ".repeat(pad);
    format!(
        "<a href=\"{href_esc}\">{label_esc}</a>{spaces}{mtime_col:16}  {size_col:>5}\n",
        href_esc = html_escape(href),
        label_esc = html_escape(label),
    )
}

fn render_ftp_document(
    index_path: &str,
    rows: &[(String, String, String, String)],
    footer_html: Option<&str>,
) -> String {
    let longest_label = rows
        .iter()
        .map(|(_, label, _, _)| label.chars().count())
        .max()
        .unwrap_or(0);
    let name_width = longest_label.max(42);
    let mut pre = String::new();
    pre.push_str(&format!(
        "{:<width$}  {:<16}   Size\n<hr>",
        "Name",
        "Last modified",
        width = name_width
    ));
    for (href, label, mtime_col, size_col) in rows {
        pre.push_str(&format_ftp_row(href, label, mtime_col, size_col, name_width));
    }
    pre.push_str("<hr>");
    let path_esc = html_escape(index_path);
    let footer = footer_html.unwrap_or("");
    format!(
        "<!DOCTYPE html>\n\
         <html lang=\"en\">\n\
         <head>\n\
           <meta charset=\"utf-8\">\n\
           <title>Index of {path_esc}</title>\n\
           <link rel=\"stylesheet\" href=\"/v1/downloads/index.css\">\n\
         </head>\n\
         <body>\n\
         <h1>Index of {path_esc}</h1>\n\
         <pre>{pre}</pre>\n\
         {footer}\
         </body>\n\
         </html>\n"
    )
}

pub(crate) fn render_root_index_response(
    base_url: &str,
    release_version: &str,
    channel: &str,
    rows: &[PublishedBinary],
    meta_sizes: RootMetaSizes,
    headers: &HeaderMap,
    head_only: bool,
) -> Response {
    let mut sorted_tools: Vec<&str> = ALLOWED_DOWNLOAD_TOOLS.to_vec();
    sorted_tools.sort_unstable();

    let mut dir_entries_json: Vec<Value> = Vec::with_capacity(sorted_tools.len());
    let mut ftp_rows: Vec<(String, String, String, String)> = Vec::new();
    let mut total_published_files: usize = 0;
    let mut total_published_bytes: u64 = 0;
    let mut global_latest_mtime: u64 = 0;

    for tool in sorted_tools {
        let mut available_count: usize = 0;
        let mut tool_bytes: u64 = 0;
        let mut tool_latest_mtime: u64 = 0;
        let mut tool_version: Option<String> = None;
        let mut tool_files_json: Vec<Value> = Vec::new();

        for row in rows {
            if row.tool != tool {
                continue;
            }
            if let (Some(digest), Some(sz)) = (&row.sha256, row.size_bytes) {
                available_count += 1;
                tool_bytes = tool_bytes.saturating_add(sz);
                let mtime = row.mtime_secs.unwrap_or(0);
                if mtime > tool_latest_mtime {
                    tool_latest_mtime = mtime;
                }
                if tool_version.is_none() {
                    tool_version = row.version.clone();
                }
                let fname = artifact_download_filename(&row.tool, &row.target, row.version.as_deref());
                tool_files_json.push(json!({
                    "name": fname,
                    "target": row.target,
                    "version": row.version,
                    "path": format!("/v1/downloads/{}/{}", row.tool, fname),
                    "download_url": format!("{base_url}/v1/downloads/{}/{}", row.tool, fname),
                    "legacy_download_url": format!("{base_url}/v1/downloads/{}/{}", row.tool, row.target),
                    "size_bytes": sz,
                    "last_modified": (mtime > 0).then(|| format_unix_rfc3339(mtime)),
                    "sha256": digest,
                }));
            }
        }

        if tool_latest_mtime > global_latest_mtime {
            global_latest_mtime = tool_latest_mtime;
        }
        total_published_files += available_count;
        total_published_bytes = total_published_bytes.saturating_add(tool_bytes);

        if available_count > 0 {
            ftp_rows.push((
                format!("/v1/downloads/{tool}/"),
                format!("{tool}/"),
                format_ftp_mtime(tool_latest_mtime),
                String::from("-"),
            ));
        }

        dir_entries_json.push(json!({
            "name": format!("{tool}/"),
            "tool": tool,
            "version": tool_version,
            "type": "directory",
            "path": format!("/v1/downloads/{tool}/"),
            "url": format!("{base_url}/v1/downloads/{tool}/"),
            "published_count": available_count,
            "total_size_bytes": tool_bytes,
            "last_modified": (tool_latest_mtime > 0).then(|| format_unix_rfc3339(tool_latest_mtime)),
            "files": tool_files_json,
        }));
    }

    let meta_mtime = if global_latest_mtime > 0 {
        global_latest_mtime
    } else {
        meta_sizes.updated_unix_secs
    };
    let meta_mtime_str = format_ftp_mtime(meta_mtime);

    let meta_entries: [(&str, &str, u64, &str); 3] = [
        (
            "checksums.txt",
            "/v1/downloads/checksums.txt",
            meta_sizes.checksums_bytes,
            "text/plain",
        ),
        (
            "manifest",
            "/v1/downloads/manifest",
            meta_sizes.manifest_bytes,
            "application/json",
        ),
        (
            "manifest.sig",
            "/v1/downloads/manifest.sig",
            meta_sizes.manifest_sig_bytes,
            "text/plain",
        ),
    ];

    for (name, path, sz, _) in &meta_entries {
        ftp_rows.push((
            (*path).to_string(),
            (*name).to_string(),
            meta_mtime_str.clone(),
            format_ftp_size(*sz),
        ));
    }

    if prefers_json(headers) {
        let meta_files_json: Vec<Value> = meta_entries
            .iter()
            .map(|(name, path, sz, ct)| {
                json!({
                    "name": name,
                    "type": "file",
                    "content_type": ct,
                    "path": path,
                    "url": format!("{base_url}{path}"),
                    "size_bytes": sz,
                    "last_modified": (meta_mtime > 0).then(|| format_unix_rfc3339(meta_mtime)),
                })
            })
            .collect();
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

    let html = render_ftp_document("/v1/downloads", &ftp_rows, None);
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
    rows: &[PublishedBinary],
    headers: &HeaderMap,
    head_only: bool,
) -> Response {
    let mut files_json: Vec<Value> = Vec::new();
    let mut file_rows: Vec<(String, String, String, String)> = Vec::new();
    let mut published_count: usize = 0;
    let mut total_bytes: u64 = 0;
    let mut tool_version: Option<String> = None;

    for &target in ALLOWED_DOWNLOAD_TARGETS {
        let matched = rows.iter().find(|r| r.tool == tool && r.target == target);
        let ver = matched.and_then(|r| r.version.as_deref());
        if tool_version.is_none() {
            tool_version = ver.map(String::from);
        }
        let fname = artifact_download_filename(tool, target, ver);

        if let Some(row) = matched {
            if let (Some(digest), Some(sz)) = (&row.sha256, row.size_bytes) {
                published_count += 1;
                total_bytes = total_bytes.saturating_add(sz);
                let mtime = row.mtime_secs.unwrap_or(0);
                file_rows.push((
                    format!("/v1/downloads/{tool}/{fname}"),
                    fname.clone(),
                    format_ftp_mtime(mtime),
                    format_ftp_size(sz),
                ));
                files_json.push(json!({
                    "name": fname,
                    "tool": tool,
                    "target": target,
                    "version": row.version,
                    "type": "file",
                    "available": true,
                    "path": format!("/v1/downloads/{tool}/{fname}"),
                    "download_url": format!("{base_url}/v1/downloads/{tool}/{fname}"),
                    "legacy_download_url": format!("{base_url}/v1/downloads/{tool}/{target}"),
                    "size_bytes": sz,
                    "last_modified": (mtime > 0).then(|| format_unix_rfc3339(mtime)),
                    "sha256": digest,
                }));
                continue;
            }
        }
        if !target.ends_with("-zip") {
            files_json.push(json!({
                "name": fname,
                "tool": tool,
                "target": target,
                "version": ver,
                "type": "file",
                "available": false,
                "path": format!("/v1/downloads/{tool}/{fname}"),
                "download_url": format!("{base_url}/v1/downloads/{tool}/{fname}"),
                "legacy_download_url": format!("{base_url}/v1/downloads/{tool}/{target}"),
                "size_bytes": Value::Null,
                "last_modified": Value::Null,
                "sha256": Value::Null,
            }));
        }
    }

    file_rows.sort_by(|a, b| a.1.cmp(&b.1));

    if prefers_json(headers) {
        let payload = json!({
            "schema_version": "fdai.release-downloads-index.v1",
            "path": format!("/v1/downloads/{tool}/"),
            "parent": "/v1/downloads/",
            "public_base_url": base_url,
            "release_version": release_version,
            "channel": channel,
            "tool": tool,
            "tool_version": tool_version,
            "published_file_count": published_count,
            "total_size_bytes": total_bytes,
            "files": files_json,
        });
        return json_resp(StatusCode::OK, &payload, &[], head_only);
    }

    let mut ftp_rows: Vec<(String, String, String, String)> = Vec::with_capacity(file_rows.len() + 1);
    ftp_rows.push((
        String::from("/v1/downloads/"),
        String::from("Parent Directory"),
        String::from("                "),
        String::from("-"),
    ));
    ftp_rows.extend(file_rows);

    let index_path = format!("/v1/downloads/{tool}");
    let footer_html = if tool == "fdai-log-win" {
        Some(
            "<section aria-label=\"Code signing policy\">\n\
             <h2>Code signing policy</h2>\n\
             <p>Free code signing provided by <a href=\"https://about.signpath.io\" rel=\"noopener noreferrer\">SignPath.io</a>, \
             certificate by <a href=\"https://signpath.org\" rel=\"noopener noreferrer\">SignPath Foundation</a>. \
             This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. \
             See the <a href=\"https://github.com/dotnetpower/fdai/blob/main/tools_rs/fdai-log-win/README.md#code-signing-policy\" rel=\"noopener noreferrer\">full code signing policy</a>.</p>\n\
             </section>\n",
        )
    } else {
        None
    };
    let html = render_ftp_document(&index_path, &ftp_rows, footer_html);

    build_response(
        StatusCode::OK,
        "text/html; charset=utf-8",
        html.into_bytes(),
        &[("vary", String::from("Accept"))],
        head_only,
    )
}
