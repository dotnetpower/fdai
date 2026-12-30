// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Request-origin guards shared by every loopback-bound FDAI HTTP surface.
//!
//! Two browser attacks reach a server that only listens on `127.0.0.1`:
//!
//! 1. **DNS rebinding.** A page on `attacker.example` re-points its own name at `127.0.0.1`, so the
//!    browser treats the local server as same-origin with the attacker. The only trace is the
//!    `Host` header, which still names the attacker. [`enforce_loopback_host`] refuses it.
//! 2. **Cross-site request forgery.** A page submits a state-changing request to another origin.
//!    [`is_cross_site_request`] recognizes it from headers that page scripts cannot forge.
#![forbid(unsafe_code)]

use axum::extract::Request;
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use std::sync::OnceLock;

/// Extra host names (comma separated) accepted by a loopback-bound server, for example the name
/// of a trusted local reverse proxy. Entries match the host without its port.
pub const EXTRA_ALLOWED_HOSTS_ENV: &str = "FDAI_LOOPBACK_ALLOWED_HOSTS";

/// Splits `host[:port]` or `[v6][:port]` and returns the lowercase host, or `None` when malformed.
#[must_use]
pub fn host_without_port(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains(['@', '/', '?', '#', '\\'])
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let valid_port = |port: &str| {
        !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
    };
    let host = if let Some(rest) = trimmed.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        if !after.is_empty() && !after.strip_prefix(':').is_some_and(valid_port) {
            return None;
        }
        host
    } else if let Some((host, port)) = trimmed.split_once(':') {
        if !valid_port(port) {
            return None;
        }
        host
    } else {
        trimmed
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// Whether `raw` (`host`, `host:port`, or `[v6]:port`) names the local machine.
#[must_use]
pub fn is_loopback_host(raw: &str) -> bool {
    host_without_port(raw).is_some_and(|h| matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1"))
}

/// Returns the authority of an `http(s)://authority[/...]` header value.
#[must_use]
pub fn url_authority(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))?;
    rest.split(['/', '?', '#', '\\']).next().filter(|a| !a.is_empty())
}

fn parse_extra_hosts(raw: &str) -> Vec<String> {
    raw.split(',')
        .filter_map(host_without_port)
        .filter(|h| h != "*")
        .collect()
}

fn extra_allowed_hosts() -> &'static [String] {
    static HOSTS: OnceLock<Vec<String>> = OnceLock::new();
    HOSTS.get_or_init(|| {
        std::env::var(EXTRA_ALLOWED_HOSTS_ENV)
            .map(|raw| parse_extra_hosts(&raw))
            .unwrap_or_default()
    })
}

/// Whether a loopback-bound server may answer a request that names `host`.
///
/// Every browser sends `Host`, so a request without it is not a rebinding attempt.
#[must_use]
pub fn is_allowed_loopback_request_host(host: Option<&str>, extra: &[String]) -> bool {
    let Some(raw) = host else {
        return true;
    };
    host_without_port(raw)
        .is_some_and(|h| is_loopback_host(raw) || extra.iter().any(|allowed| *allowed == h))
}

/// Middleware for servers bound to a loopback address: refuses requests addressed to another name.
pub async fn enforce_loopback_host(req: Request, next: Next) -> Response {
    let header_host = req.headers().get(header::HOST).map(|v| v.to_str().unwrap_or(""));
    let host = req.uri().authority().map(|a| a.as_str()).or(header_host);
    if is_allowed_loopback_request_host(host, extra_allowed_hosts())
        && is_allowed_loopback_request_host(header_host, extra_allowed_hosts())
    {
        return next.run(req).await;
    }
    (
        StatusCode::MISDIRECTED_REQUEST,
        [(header::CACHE_CONTROL, "no-store")],
        axum::Json(serde_json::json!({
            "error": "host_not_allowed",
            "message": "This server only answers requests addressed to the local machine."
        })),
    )
        .into_response()
}

/// Whether a browser sent this request from another site.
///
/// `allowed_origins` lists exact origins (`scheme://host[:port]`) that may call this server.
/// Requests without browser headers (service calls, webhooks, CLIs) are not cross-site.
#[must_use]
pub fn is_cross_site_request(headers: &HeaderMap, allowed_origins: &[String]) -> bool {
    let text = |name: &str| headers.get(name).map(|v| v.to_str().unwrap_or("").trim());
    if let Some(origin) = text("origin") {
        if allowed_origins.iter().any(|o| o.eq_ignore_ascii_case(origin)) {
            return false;
        }
        let Some(authority) = url_authority(origin) else {
            return true;
        };
        let forwarded = text("x-forwarded-host").and_then(|v| v.split(',').next());
        return ![text("host"), forwarded].into_iter().flatten().any(|host| {
            let host = host.trim();
            !host.is_empty()
                && (host.eq_ignore_ascii_case(authority)
                    || (is_loopback_host(host) && is_loopback_host(authority)))
        });
    }
    text("sec-fetch-site").is_some_and(|site| site.eq_ignore_ascii_case("cross-site"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|(k, v)| (header::HeaderName::from_static(k), HeaderValue::from_static(v)))
            .collect()
    }

    #[test]
    fn rebound_hosts_are_refused_and_local_names_are_accepted() {
        let extra = parse_extra_hosts("proxy.internal, bad/host");
        for ok in ["127.0.0.1", "127.0.0.1:5290", "LOCALHOST:5290", "[::1]:5290", "proxy.internal:443"] {
            assert!(is_allowed_loopback_request_host(Some(ok), &extra), "{ok}");
        }
        for bad in [
            "attacker.example",
            "attacker.example:5290",
            "127.0.0.1.attacker.example",
            "localhost.attacker.example:5290",
            "127.0.0.1@attacker.example",
            "127.0.0.1:5290:1",
            "",
        ] {
            assert!(!is_allowed_loopback_request_host(Some(bad), &extra), "{bad}");
        }
        assert!(is_allowed_loopback_request_host(None, &extra));
    }

    #[test]
    fn cross_site_requests_are_recognized() {
        let host = ("host", "console.example.com");
        let allowed = vec![String::from("https://partner.example.com")];
        for (pairs, cross) in [
            (vec![host], false),
            (vec![host, ("origin", "https://console.example.com")], false),
            (vec![host, ("origin", "https://partner.example.com")], false),
            (vec![host, ("origin", "https://attacker.example")], true),
            (vec![host, ("origin", "https://console.example.com.attacker.example")], true),
            (vec![host, ("origin", "null")], true),
            (vec![host, ("origin", "http://127.0.0.1:5290")], true),
            (vec![host, ("sec-fetch-site", "cross-site")], true),
            (vec![host, ("sec-fetch-site", "same-origin")], false),
            (vec![("host", "127.0.0.1:5290"), ("origin", "http://localhost:5273")], false),
            (
                vec![
                    ("host", "10.0.0.4:5290"),
                    ("x-forwarded-host", "console.example.com"),
                    ("origin", "https://console.example.com"),
                ],
                false,
            ),
        ] {
            assert_eq!(is_cross_site_request(&headers(&pairs), &allowed), cross, "{pairs:?}");
        }
    }
}
