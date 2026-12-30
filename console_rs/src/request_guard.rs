// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Console-wide request and page guards: cross-site write refusal and the page script policy.

use axum::{
    body::{to_bytes, Body},
    extract::State,
    http::{header, HeaderValue, Method, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use fdai_http_runtime::base64::{engine::general_purpose::STANDARD, Engine as _};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, OnceLock, RwLock};

const MAX_HTML_BYTES: usize = 16 * 1024 * 1024;
const MAX_CACHED_POLICIES: usize = 256;

/// Refuses state-changing requests that a browser sent from another site.
///
/// Runs in front of every route, so a write handler that forgets its own origin check is covered.
pub async fn refuse_cross_site_writes(
    State(allowed_origins): State<Arc<Vec<String>>>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if safe || !fdai_http_runtime::host_guard::is_cross_site_request(req.headers(), &allowed_origins)
    {
        return next.run(req).await;
    }
    (
        StatusCode::FORBIDDEN,
        [(header::CACHE_CONTROL, "no-store")],
        Json(serde_json::json!({
            "error": "cross_origin_mutation_denied",
            "message": "A page on another site sent this request, so the console refused it."
        })),
    )
        .into_response()
}

/// Collects the CSP hash of every inline `<script>` in a page.
fn inline_script_hashes(html: &str) -> BTreeSet<String> {
    let lower = html.to_ascii_lowercase();
    let mut hashes = BTreeSet::new();
    let mut from = 0;
    while let Some(start) = lower[from..].find("<script").map(|p| from + p) {
        let Some(open_end) = lower[start..].find('>').map(|p| start + p + 1) else {
            break;
        };
        let Some(close) = lower[open_end..].find("</script").map(|p| open_end + p) else {
            break;
        };
        let external = lower[start..open_end]
            .split_ascii_whitespace()
            .any(|attr| attr.starts_with("src="));
        if !external && close > open_end {
            // Browsers normalize line endings before they hash the script text.
            let body = html[open_end..close].replace("\r\n", "\n").replace('\r', "\n");
            let encoded = STANDARD.encode(digest(&SHA256, body.as_bytes()));
            hashes.insert(format!("'sha256-{encoded}'"));
        }
        from = close;
    }
    hashes
}

/// Only this page talks to Microsoft from the browser, with the sign-in of the person who uses it.
const LOG_SETUP_PAGE: &str = "/setup/logs";
const LOG_SETUP_HOSTS: &str = " https://login.microsoftonline.com https://management.azure.com";

fn page_policy(html: &str, connect: &str, frames: &str) -> String {
    let hashes: String = inline_script_hashes(html)
        .into_iter()
        .map(|h| format!(" {h}"))
        .collect();
    format!(
        // fdai-ignore: fdai-ql/client-csp-unsafe-directive reason=only styles may be inline, inline scripts need a hash
        "default-src 'self'; script-src 'self'{hashes}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'{connect}; \
         object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'{frames}"
    )
}

/// Adds a Content-Security-Policy to HTML pages that do not carry their own.
///
/// Only the console's own files and the exact inline scripts it rendered may run, so injected
/// markup cannot execute. Must run outside every layer that rewrites HTML and inside compression.
pub async fn apply_page_script_policy(req: Request<Body>, next: Next) -> Response {
    let connect = if req.uri().path() == LOG_SETUP_PAGE { LOG_SETUP_HOSTS } else { "" };
    let frames = if crate::teams_tab::opens_in_teams(req.uri().path()) { crate::teams_tab::TEAMS_HOSTS } else { "" };
    let resp = next.run(req).await;
    let is_html = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim_start().to_ascii_lowercase().starts_with("text/html"));
    if !is_html
        || resp.headers().contains_key(header::CONTENT_SECURITY_POLICY)
        || resp.headers().contains_key(header::CONTENT_ENCODING)
    {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_HTML_BYTES).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };

    static POLICIES: OnceLock<RwLock<HashMap<(u64, usize, &str, &str), HeaderValue>>> = OnceLock::new();
    let cache = POLICIES.get_or_init(RwLock::default);
    let key = (crate::perf_http::fnv1a_64(&bytes), bytes.len(), connect, frames);
    let cached = cache.read().ok().and_then(|c| c.get(&key).cloned());
    let policy = match cached {
        Some(policy) => policy,
        None => {
            let text = page_policy(&String::from_utf8_lossy(&bytes), connect, frames);
            let policy = HeaderValue::from_str(&text)
                .unwrap_or_else(|_| HeaderValue::from_static("default-src 'self'"));
            if let Ok(mut c) = cache.write() {
                if c.len() >= MAX_CACHED_POLICIES {
                    c.clear();
                }
                c.insert(key, policy.clone());
            }
            policy
        }
    };
    parts.headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    Response::from_parts(parts, Body::from(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rendered_inline_scripts_are_allowed_to_run() {
        let html = "<head><script>alert(1)</script><script src=\"/a.js\"></script>\
                    <SCRIPT type=\"text/javascript\">a\r\nb</SCRIPT></head>";
        let hashes = inline_script_hashes(html);
        assert_eq!(hashes.len(), 2);
        let expected = STANDARD.encode(digest(&SHA256, b"a\nb"));
        assert!(hashes.contains(&format!("'sha256-{expected}'")));

        let policy = page_policy(html, "", "");
        let script_src = policy.split(';').find(|d| d.contains("script-src")).unwrap_or("");
        assert!(!script_src.contains("unsafe-inline") && !script_src.contains("unsafe-eval"));
    }
}
