// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One bounded request to a place that holds documents. It never follows a redirect by itself, so a sign-in stays
//! with the address it was made for, and it never reaches this computer or the services of Azure behind it.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use fdai_http_runtime::{
    http_body_util::{BodyExt as _, Full, Limited},
    hyper::{self, body::Bytes, Request, StatusCode, Uri},
    hyper_rustls::HttpsConnectorBuilder,
    hyper_util::{
        client::legacy::{
            connect::{dns::Name, HttpConnector},
            Client,
        },
        rt::TokioExecutor,
    },
};
use serde_json::Value;

const TIME: Duration = Duration::from_secs(20);
pub(super) const MAX_BYTES: usize = 10 * 1024 * 1024;

#[derive(Debug)]
pub(super) enum Stop {
    Because(&'static str),
    Moved(String),
}

impl From<&'static str> for Stop {
    fn from(code: &'static str) -> Self {
        Self::Because(code)
    }
}

impl Stop {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Because(code) => code,
            Self::Moved(_) => "source_moved",
        }
    }
}

pub(super) struct Got {
    pub body: Vec<u8>,
    pub kind: String,
}

/// An address where no document can be: this computer, the address that gives out tokens in Azure, and the like.
/// A server of the own network is allowed, because an Owner names it.
pub(super) fn is_out_of_bounds(ip: IpAddr) -> bool {
    let plain = match ip {
        IpAddr::V4(v4) => v4,
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4,
            None => return v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || (v6.segments()[0] & 0xffc0) == 0xfe80 || [0x0064, 0x2002].contains(&v6.segments()[0]),
        },
    };
    plain.is_loopback() || plain.is_link_local() || plain.is_multicast() || plain.is_broadcast() || plain.octets()[0] == 0 || plain == Ipv4Addr::new(168, 63, 129, 16)
}

/// The checked addresses are the ones that are connected to, so a name cannot answer differently a moment later.
async fn resolve(name: Name) -> Result<std::vec::IntoIter<SocketAddr>, std::io::Error> {
    let all: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|found| !is_out_of_bounds(found.ip())).collect();
    if all.is_empty() { Err(std::io::Error::other("no usable address")) } else { Ok(all.into_iter()) }
}

/// Headers that go with each request, such as a sign-in.
#[derive(Default)]
pub(super) struct Caller {
    pub headers: Vec<(&'static str, String)>,
    /// A stand-in on this computer for tests. It gets the host as the first part of the path.
    pub instead: Option<String>,
}

impl Caller {
    pub(super) async fn get(&self, address: &str) -> Result<Got, Stop> {
        self.ask(address, None).await
    }

    pub(super) async fn json(&self, address: &str, body: Option<&Value>) -> Result<Value, &'static str> {
        let got = self.ask(address, body).await.map_err(Stop::code)?;
        serde_json::from_slice(&got.body).map_err(|_| "source_unreadable")
    }

    pub(super) async fn ask(&self, address: &str, body: Option<&Value>) -> Result<Got, Stop> {
        let target = match (&self.instead, address.strip_prefix("https://")) {
            (Some(base), Some(rest)) => format!("{base}/{rest}"),
            (None, Some(_)) => address.to_string(),
            _ => return Err("source_address_invalid".into()),
        };
        let mut request = Request::builder().method(if body.is_some() { "POST" } else { "GET" }).uri(&target)
            .header("accept", "application/json, text/html, text/markdown, text/plain, */*;q=0.5")
            .header("user-agent", "fdai-console-documents/1.0");
        for (name, value) in &self.headers {
            request = request.header(*name, value);
        }
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let sent = body.map_or_else(String::new, Value::to_string);
        let request = request.body(Full::new(Bytes::from(sent))).map_err(|_| "source_address_invalid")?;
        let mut http = HttpConnector::new_with_resolver(tower::service_fn(resolve));
        http.enforce_http(false);
        let https = HttpsConnectorBuilder::new().with_webpki_roots().https_or_http().enable_http1().wrap_connector(http);
        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
        let answer = tokio::time::timeout(TIME, client.request(request)).await.map_err(|_| "source_unreachable")?.map_err(|_| "source_unreachable")?;
        let header = |name: &str| answer.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        match answer.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => return Err("source_sign_in_refused".into()),
            StatusCode::FORBIDDEN => return Err("source_no_access".into()),
            StatusCode::NOT_FOUND | StatusCode::GONE => return Err("source_not_found".into()),
            StatusCode::TOO_MANY_REQUESTS => return Err("source_busy".into()),
            status if status.is_redirection() => return Err(Stop::Moved(header("location"))),
            _ => return Err("source_unreachable".into()),
        }
        let kind = header("content-type").to_ascii_lowercase();
        let body = tokio::time::timeout(TIME, Limited::new(answer.into_body(), MAX_BYTES).collect()).await.map_err(|_| "source_unreachable")?.map_err(|_| "source_too_large")?;
        Ok(Got { body: body.to_bytes().to_vec(), kind })
    }
}

/// The host and the path of an address that a person typed. Only HTTPS, without a name or password in it.
pub(super) fn parts(address: &str) -> Option<(String, String)> {
    let address = address.trim();
    if address.len() > 1000 || address.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let uri: Uri = address.split('#').next()?.parse().ok()?;
    let authority = uri.authority()?;
    let host = authority.host().trim_end_matches('.').to_ascii_lowercase();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let is_odd = bare.parse::<IpAddr>().map_or_else(|_| !bare.contains('.') || bare.ends_with(".localhost") || bare.split('.').all(|part| part.starts_with(|c: char| c.is_ascii_digit())), is_out_of_bounds);
    if uri.scheme_str() != Some("https") || authority.as_str().contains('@') || is_odd {
        return None;
    }
    let host = authority.port_u16().filter(|port| *port != 443).map_or_else(|| host.clone(), |port| format!("{host}:{port}"));
    Some((host, uri.path_and_query().map_or("/", hyper::http::uri::PathAndQuery::as_str).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_and_the_token_address_are_out_of_bounds() {
        for ip in ["127.0.0.1", "169.254.169.254", "168.63.129.16", "0.0.0.0", "::1", "::ffff:169.254.169.254", "fe80::1", "64:ff9b::a9fe:a9fe"] {
            assert!(is_out_of_bounds(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["10.1.2.3", "192.168.0.4", "20.50.1.1", "2603:1030::1", "fd00::1"] {
            assert!(!is_out_of_bounds(ip.parse().unwrap()), "{ip}");
        }
        for bad in ["http://wiki.example.com/", "https://localhost/", "https://169.254.169.254/metadata", "https://a:b@wiki.example.com/", "https://0177.0.0.1/", "https://2130706433/", "https://wiki/", "ftp://x.example.com", "https://x.example.com/a b"] {
            assert_eq!(parts(bad), None, "{bad}");
        }
        assert_eq!(parts(" https://Wiki.Example.com/run?a=1#top "), Some(("wiki.example.com".into(), "/run?a=1".into())));
        assert_eq!(parts("https://10.1.2.3:8443"), Some(("10.1.2.3:8443".into(), "/".into())));
    }
}
