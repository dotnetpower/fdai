// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Decides whether a URL or host names this machine.
//!
//! Compare the whole host. A prefix check such as `starts_with("http://127.0.0.1")` also accepts
//! `http://127.0.0.1.example.com` and `http://127.0.0.1:80@example.com`, which are other machines.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

const LOOPBACK_HOSTS: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

/// Returns the loopback host of a `host[:port]` authority, or `None` for every other authority,
/// including one that carries user information or a port that is not a number.
#[must_use]
pub fn loopback_authority_host(authority: &str) -> Option<&'static str> {
    LOOPBACK_HOSTS.into_iter().find(|host| {
        let Some(head) = authority.get(..host.len()) else {
            return false;
        };
        let after_host = &authority[host.len()..];
        head.eq_ignore_ascii_case(host)
            && (after_host.is_empty() || after_host.strip_prefix(':').is_some_and(is_port))
    })
}

/// Returns the loopback host of an `http://` or `https://` URL, or `None` for every other URL.
#[must_use]
pub fn loopback_url_host(url: &str) -> Option<&'static str> {
    let after_scheme = strip_scheme(url, "http://").or_else(|| strip_scheme(url, "https://"))?;
    loopback_authority_host(after_scheme.split(['/', '?', '#']).next()?)
}

/// True only for a plain `http://` URL whose host is this machine.
#[must_use]
pub fn is_loopback_http_url(url: &str) -> bool {
    strip_scheme(url, "http://").is_some() && loopback_url_host(url).is_some()
}

/// True for any `https://` URL and for a plain `http://` URL that stays on this machine.
#[must_use]
pub fn is_https_or_loopback_http_url(url: &str) -> bool {
    url.starts_with("https://") || is_loopback_http_url(url)
}

fn is_port(raw: &str) -> bool {
    raw.bytes().all(|b| b.is_ascii_digit()) && raw.parse::<u16>().is_ok()
}

fn strip_scheme<'a>(url: &'a str, scheme: &str) -> Option<&'a str> {
    let head = url.get(..scheme.len())?;
    head.eq_ignore_ascii_case(scheme)
        .then(|| &url[scheme.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_every_form_of_a_local_address() {
        for url in [
            "http://127.0.0.1",
            "http://127.0.0.1/",
            "http://127.0.0.1:8021",
            "http://127.0.0.1:8021/api?next=http://example.com#top",
            "http://127.0.0.1?x=1",
            "http://localhost:5290/overview",
            "HTTP://LocalHost",
            "http://[::1]",
            "http://[::1]:65535/x",
        ] {
            assert!(is_loopback_http_url(url), "{url}");
        }
        assert_eq!(
            loopback_url_host("https://LOCALHOST:8443/cb"),
            Some("localhost")
        );
        assert_eq!(loopback_authority_host("[::1]:80"), Some("[::1]"));
    }

    #[test]
    fn rejects_local_lookalike_addresses() {
        for url in [
            "http://127.0.0.1.evil.example",
            "http://localhost.evil.example/",
            "http://localhostevil.example",
            "http://127.0.0.10",
            "http://127.0.0.1@evil.example",
            "http://127.0.0.1:80@evil.example/",
            "http://localhost:x@evil.example",
            "http://[::1]@evil.example",
            "http://[::1].evil.example",
            "http://127.0.0.1\\@evil.example",
            "http://127.0.0.1%2f@evil.example",
            "http://user@127.0.0.1",
            "http://127.0.0.1:",
            "http://127.0.0.1:65536",
            "http://127.0.0.1:+80",
            "http://127.0.0.1 .evil.example",
            "http://évil.example",
            "http://",
            "127.0.0.1",
            "ftp://127.0.0.1",
            "",
        ] {
            assert!(!is_loopback_http_url(url), "{url}");
            assert!(!is_https_or_loopback_http_url(url), "{url}");
        }
        assert!(!is_loopback_http_url("https://127.0.0.1"));
        assert!(is_https_or_loopback_http_url("https://hub.example.com"));
    }
}
