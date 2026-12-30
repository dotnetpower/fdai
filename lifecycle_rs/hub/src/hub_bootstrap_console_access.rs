// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks from this computer whether a new installation opens, and which step stops it.
//!
//! The installation itself can be correct while the operator's network does not know the private name
//! or blocks the private address. The Hub looks up the name, connects to TCP 443 and reads `/healthz`.
//! The browser can take another path than the Hub, for example through a proxy or when the Hub runs in
//! WSL, so the wizard also loads `/setup/console-probe`, which asks the same address in the browser.
//! Only the address of the finished installation is checked. The request cannot name another one.

use super::*;
use std::net::{IpAddr, SocketAddr};
use std::process::Stdio;
use std::time::Duration;

const DNS_TIMEOUT: Duration = Duration::from_secs(6);
const TCP_TIMEOUT: Duration = Duration::from_secs(6);
const HTTPS_TIMEOUT_SECS: u64 = 10;
const PROBE_JS: &str = include_str!("../assets/fdai_lifecycle_hub/setup_ui/console-probe.js");

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AccessTarget {
    pub(super) host: String,
    pub(super) port: u16,
    /// Address that Azure assigned to the environment, when the installation reported it.
    pub(super) ip: Option<IpAddr>,
    /// DNS zone that Azure keeps for the environment. A custom domain is outside of it.
    pub(super) zone: Option<String>,
    pub(super) vnet_cidr: Option<String>,
}

/// Host and port of an HTTPS address. The characters are limited because the host becomes a command
/// argument and a part of a response header.
fn host_and_port(url: &str) -> Option<(String, u16)> {
    let authority = url.trim().strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (authority, 443),
    };
    let label = |l: &str| {
        !l.is_empty() && !l.starts_with('-') && !l.ends_with('-') && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    (host.len() <= 253 && host.contains('.') && host.split('.').all(label)).then(|| (host.to_ascii_lowercase(), port))
}

pub(super) fn access_target(s: &BootstrapSessionState) -> Option<AccessTarget> {
    if s.phase != "ready" || !s.deployment_ready {
        return None;
    }
    let (host, port) = host_and_port(s.console_url.as_deref()?)?;
    let actuals = s
        .execution
        .as_ref()
        .filter(|e| !e.dry_run && e.status == "succeeded")
        .and_then(|e| crate::hub_bootstrap_whitelist::extract_network_actuals(&e.log_tail))
        .unwrap_or_default();
    let zone = actuals
        .aca_default_domain
        .map(|z| z.trim().to_ascii_lowercase())
        .filter(|z| !z.is_empty() && host.ends_with(&format!(".{z}")))
        .or_else(|| host.split_once('.').map(|(_, z)| z.to_string()).filter(|z| z.ends_with(".azurecontainerapps.io")));
    Some(AccessTarget {
        host,
        port,
        ip: actuals.aca_static_ip.and_then(|ip| ip.trim().parse().ok()),
        zone,
        vnet_cidr: actuals.vnet_cidr,
    })
}

pub(super) fn is_private(ip: IpAddr) -> bool {
    match ip {
        // 100.64.0.0/10 is shared address space, which company networks also use internally.
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || (v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64),
        IpAddr::V6(v6) => v6.is_loopback() || v6.segments()[0] & 0xfe00 == 0xfc00,
    }
}

async fn look_up(host: &str, port: u16) -> (&'static str, Vec<IpAddr>) {
    match tokio::time::timeout(DNS_TIMEOUT, tokio::net::lookup_host((host, port))).await {
        Ok(Ok(found)) => {
            let mut ips: Vec<IpAddr> = Vec::new();
            for address in found {
                if !ips.contains(&address.ip()) {
                    ips.push(address.ip());
                }
            }
            ips.sort_by_key(IpAddr::is_ipv6);
            if ips.is_empty() { ("missing", ips) } else { ("ok", ips) }
        }
        Ok(Err(_)) => ("missing", Vec::new()),
        Err(_) => ("timeout", Vec::new()),
    }
}

async fn connect(ip: IpAddr, port: u16) -> &'static str {
    use std::io::ErrorKind;
    match tokio::time::timeout(TCP_TIMEOUT, tokio::net::TcpStream::connect(SocketAddr::new(ip, port))).await {
        Ok(Ok(_)) => "ok",
        Ok(Err(e)) => match e.kind() {
            ErrorKind::ConnectionRefused => "refused",
            ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable => "unreachable",
            _ => "timeout",
        },
        Err(_) => "timeout",
    }
}

/// Reads the curl result: its exit code and the HTTP status that it printed.
pub(super) fn https_state(exit: Option<i32>, status: u16) -> &'static str {
    match exit {
        Some(0) if (200..400).contains(&status) => "ok",
        Some(0) if status == 403 => "forbidden",
        Some(0) => "status",
        Some(51 | 60) => "certificate",
        Some(28) => "timeout",
        // curl itself did not run or has no TLS support, so nothing is known about the network.
        None | Some(1 | 2 | 4 | 126 | 127) => "unknown",
        Some(_) => "cut",
    }
}

/// `--resolve` keeps the real name in TLS while the company DNS does not know it yet.
async fn read_health(host: &str, port: u16, ip: IpAddr) -> (&'static str, u16) {
    let address = if ip.is_ipv6() { format!("[{ip}]") } else { ip.to_string() };
    let timeout = HTTPS_TIMEOUT_SECS.to_string();
    let resolve = format!("{host}:{port}:{address}");
    let health = format!("https://{host}:{port}/healthz");
    let args = ["-q", "-sS", "--noproxy", "*", "--max-time", &timeout, "--resolve", &resolve, "-o", "/dev/null", "-w", "%{http_code}", &health];
    // fdai-ignore: fdai-ql/sc-rust-buildrs-network-exec reason=runs in the Hub and not in a build; it only reads the status code of the installed Console and drops the body
    let output = tokio::process::Command::new("curl")
        .args(args)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(Duration::from_secs(HTTPS_TIMEOUT_SECS + 2), output).await {
        Ok(Ok(out)) => {
            let status = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0);
            (https_state(out.status.code(), status), status)
        }
        Ok(Err(_)) => ("unknown", 0),
        Err(_) => ("timeout", 0),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AccessSteps {
    pub(super) dns: &'static str,
    pub(super) resolved: Vec<IpAddr>,
    /// Address that the last two steps used.
    pub(super) used: Option<IpAddr>,
    pub(super) tcp: &'static str,
    pub(super) https: &'static str,
    pub(super) http_status: u16,
}

async fn reach(steps: &mut AccessSteps, target: &AccessTarget, ip: IpAddr) {
    steps.used = Some(ip);
    steps.tcp = connect(ip, target.port).await;
    (steps.https, steps.http_status) =
        if steps.tcp == "ok" { read_health(&target.host, target.port, ip).await } else { ("skipped", 0) };
}

pub(super) async fn check_access(target: &AccessTarget) -> AccessSteps {
    let (dns, resolved) = look_up(&target.host, target.port).await;
    let mut steps = AccessSteps { dns, resolved, tcp: "skipped", https: "skipped", ..AccessSteps::default() };
    let found = steps.resolved.first().copied();
    if let Some(ip) = found.or(target.ip) {
        reach(&mut steps, target, ip).await;
    }
    // A company network can publish its own address for the name, so another address is a fault only
    // when it does not answer.
    if let Some(expected) = target.ip.filter(|ip| found.is_some() && !steps.resolved.contains(ip)) {
        if !matches!(steps.https, "ok" | "forbidden") {
            steps.dns = "other";
            reach(&mut steps, target, expected).await;
        }
    }
    steps
}

/// What has to be fixed, in the order in which a network administrator works. Empty when it opens.
pub(super) fn problems(steps: &AccessSteps) -> Vec<&'static str> {
    let mut list = Vec::new();
    match steps.tcp {
        "ok" => match steps.https {
            "forbidden" => list.push("allow"),
            "status" => list.push("not_ready"),
            "certificate" | "cut" | "timeout" => list.push("tls"),
            _ => {}
        },
        "skipped" => {}
        _ => list.push("path"),
    }
    if steps.dns != "ok" {
        list.push("name");
    }
    list
}

/// The command that lets clients behind the hub resolve a zone in the central DNS resource group.
/// The installation does not change the links of central zones, so it is offered here only.
fn central_zone_link_cli(s: &BootstrapSessionState, zone: Option<&str>) -> Option<String> {
    if s.private_dns_mode != "existing" {
        return None;
    }
    let (group, hub, zone) = (s.private_dns_resource_group.as_deref()?, s.egress.hub_vnet_id.as_deref()?, zone?);
    let subscription = s.target_subscription().0?;
    Some(format!(
        "az network private-dns link vnet create --subscription \"{subscription}\" -g \"{group}\" -z \"{zone}\" -n \"link-hub\" --virtual-network \"{hub}\" --registration-enabled false"
    ))
}

fn runs_in_wsl() -> bool {
    std::fs::read_to_string("/proc/version").is_ok_and(|v| v.to_ascii_lowercase().contains("microsoft"))
}

/// A Hub in an SSH session is usually used through a tunnel, so the browser is on another computer.
fn runs_over_ssh(connection: Option<&str>) -> bool {
    connection.is_some_and(|v| !v.trim().is_empty())
}

/// `GET /setup/api/console-access`: runs the check on every call. The page decides when to call it.
pub(super) async fn handle_setup_api_console_access(State(ctx): State<Arc<BootstrapContext>>, headers: HeaderMap) -> Response {
    let remote = ctx.hub.remote_policy.is_remote_mode();
    if let Err((status, code)) = check_bootstrap_request_origin(&headers, remote) {
        return json_resp(status, &json!({"error": code}));
    }
    let (target, internal, link_cli) = {
        let Ok(s) = ctx.session.read() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        let Some(target) = access_target(&s) else {
            return json_resp(StatusCode::OK, &json!({"state": "not_ready"}));
        };
        let link_cli = central_zone_link_cli(&s, target.zone.as_deref());
        (target, s.message.contains(crate::hub_bootstrap_egress::INTERNAL_ACCESS_NOTE), link_cli)
    };
    let steps = check_access(&target).await;
    json_resp(
        StatusCode::OK,
        &json!({
            "state": "checked",
            "host": target.host,
            "port": target.port,
            "ip": target.ip,
            "zone": target.zone,
            "vnet_cidr": target.vnet_cidr,
            "private": internal || target.ip.is_some_and(is_private),
            "same_computer": !remote && !runs_over_ssh(std::env::var("SSH_CONNECTION").ok().as_deref()),
            "wsl": runs_in_wsl(),
            "dns": steps.dns,
            "resolved": steps.resolved,
            "used_ip": steps.used,
            "tcp": steps.tcp,
            "https": steps.https,
            "http_status": steps.http_status,
            "problems": problems(&steps),
            "dns_link_cli": link_cli,
        }),
    )
}

/// `GET /setup/console-probe`: a page without content that the wizard loads in a hidden frame. Its
/// policy allows a request to the new installation only, so the policy of the wizard stays closed.
pub(super) async fn handle_console_probe(State(ctx): State<Arc<BootstrapContext>>) -> Response {
    let target = ctx.session.read().ok().and_then(|s| access_target(&s));
    let origin = target.map_or_else(String::new, |t| format!("https://{}:{}", t.host, t.port));
    let connect = if origin.is_empty() { "'none'" } else { origin.as_str() };
    let policy = format!(
        "default-src 'none'; script-src 'self'; connect-src {connect}; frame-ancestors 'self'; base-uri 'none'; form-action 'none'"
    );
    let body = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Connection check</title></head><body data-origin=\"{origin}\"><script src=\"/setup/console-probe.js\"></script></body></html>"
    );
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(HeaderName::from_static("x-content-type-options"), "nosniff")
        .header(HeaderName::from_static("x-frame-options"), "SAMEORIGIN")
        .header(HeaderName::from_static("referrer-policy"), "no-referrer")
        .header(HeaderName::from_static("content-security-policy"), policy)
        .body(Body::from(body))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

pub(super) async fn handle_console_probe_js() -> Response {
    build_response(StatusCode::OK, "application/javascript; charset=utf-8", PROBE_JS.as_bytes().to_vec(), &[])
}

#[cfg(test)]
#[path = "hub_bootstrap_console_access_tests.rs"]
mod tests;
