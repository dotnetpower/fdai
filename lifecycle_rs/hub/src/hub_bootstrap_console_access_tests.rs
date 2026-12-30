// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use tokio::io::AsyncWriteExt;

const ZONE: &str = "example-12345678.koreacentral.azurecontainerapps.io";

fn finished(url: &str, actuals: &Value) -> BootstrapSessionState {
    let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
    s.phase = String::from("ready");
    s.deployment_ready = true;
    s.console_url = Some(url.to_string());
    let line = format!("FDAI_NETWORK_ACTUALS_JSON={actuals}\nDone");
    s.execution = Some(
        serde_json::from_value(json!({
            "job_id": "job", "request_id": "request", "review_id": "review", "status": "succeeded", "dry_run": false,
            "runtime_platform": "container-apps", "database_placement": "postgres-aca", "region": "koreacentral",
            "started_at": "2026-01-01T00:00:00Z", "command_preview": "",
            // The stored log is masked, and the check needs the address after masking.
            "log_tail": crate::hub_bootstrap_exec::redact_log_secrets(&line),
        }))
        .expect("execution record"),
    );
    s
}

fn target(host: &str, port: u16, ip: Option<&str>) -> AccessTarget {
    AccessTarget { host: host.into(), port, ip: ip.map(|v| v.parse().unwrap()), zone: None, vnet_cidr: None }
}

#[test]
fn only_the_finished_installation_is_checked() {
    let actuals = json!({"console_fqdn": format!("ca-console.{ZONE}"), "aca_default_domain": ZONE, "aca_static_ip": "10.20.0.12", "vnet_cidr": "10.20.0.0/24"});
    let mut s = finished(&format!("https://ca-console.{ZONE}/"), &actuals);
    let found = access_target(&s).expect("target");
    assert_eq!((found.host.as_str(), found.port), (format!("ca-console.{ZONE}").as_str(), 443));
    assert_eq!(found.ip, Some("10.20.0.12".parse().unwrap()));
    assert_eq!((found.zone.as_deref(), found.vnet_cidr.as_deref()), (Some(ZONE), Some("10.20.0.0/24")));

    s.console_url = Some(String::from("https://console.example.com"));
    assert_eq!(access_target(&s).expect("custom domain").zone, None, "a custom domain is not in the Azure zone");
    for url in ["http://console.example.com", "https://localhost", "https://a b.example.com", "https://x.example.com;script-src *", "https://u:p@x.example.com"] {
        s.console_url = Some(url.to_string());
        assert_eq!(access_target(&s), None, "{url}");
    }
    s.console_url = Some(String::from("https://console.example.com"));
    s.deployment_ready = false;
    assert_eq!(access_target(&s), None);
}

#[test]
fn the_link_command_is_offered_only_for_central_zones() {
    let hub = "/subscriptions/00000000-0000-0000-0000-000000000002/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub";
    let mut s = finished("https://console.example.com", &json!({}));
    s.accounts = vec![json!({"id": "00000000-0000-0000-0000-000000000001", "name": "Test", "tenant_id": "t"})];
    s.private_dns_resource_group = Some(String::from("rg-dns"));
    s.egress.hub_vnet_id = Some(hub.to_string());
    s.private_dns_mode = String::from("auto");
    assert_eq!(central_zone_link_cli(&s, Some(ZONE)), None);
    s.private_dns_mode = String::from("existing");
    assert_eq!(central_zone_link_cli(&s, None), None);
    let command = central_zone_link_cli(&s, Some(ZONE)).expect("command");
    for part in ["-g \"rg-dns\"", ZONE, hub] {
        assert!(command.contains(part), "{command}");
    }
}

#[test]
fn curl_results_and_private_addresses_are_read() {
    let cases = [
        (Some(0), 200, "ok"), (Some(0), 302, "ok"), (Some(0), 403, "forbidden"), (Some(0), 503, "status"),
        (Some(60), 0, "certificate"), (Some(35), 0, "cut"), (Some(28), 0, "timeout"), (Some(127), 0, "unknown"), (None, 0, "unknown"),
    ];
    for (exit, status, expected) in cases {
        assert_eq!(https_state(exit, status), expected, "{exit:?} {status}");
    }
    for (ip, private) in [("10.0.0.1", true), ("172.20.0.1", true), ("100.64.1.1", true), ("100.128.0.1", false), ("203.0.113.5", false), ("fd00::1", true)] {
        assert_eq!(is_private(ip.parse().unwrap()), private, "{ip}");
    }
    assert!(runs_over_ssh(Some("10.0.0.5 50000 10.0.0.4 22")));
    assert!(!runs_over_ssh(Some("")) && !runs_over_ssh(None));
}

#[test]
fn each_blocked_step_names_what_to_fix() {
    let steps = |dns, tcp, https| AccessSteps { dns, tcp, https, ..AccessSteps::default() };
    assert!(problems(&steps("ok", "ok", "ok")).is_empty());
    assert!(problems(&steps("ok", "ok", "unknown")).is_empty(), "a check that did not run proves nothing");
    assert_eq!(problems(&steps("missing", "ok", "ok")), ["name"]);
    assert_eq!(problems(&steps("missing", "timeout", "skipped")), ["path", "name"]);
    assert_eq!(problems(&steps("missing", "skipped", "skipped")), ["name"]);
    assert_eq!(problems(&steps("ok", "refused", "skipped")), ["path"]);
    assert_eq!(problems(&steps("ok", "ok", "cut")), ["tls"]);
    assert_eq!(problems(&steps("ok", "ok", "forbidden")), ["allow"]);
    assert_eq!(problems(&steps("ok", "ok", "status")), ["not_ready"]);
}

/// Accepts connections and answers each with bytes that are not TLS.
async fn plain_listener() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").await;
        }
    });
    port
}

#[tokio::test]
async fn an_unknown_name_does_not_hide_the_state_of_the_address() {
    let port = plain_listener().await;
    let steps = check_access(&target("console.example.invalid", port, Some("127.0.0.1"))).await;
    assert_ne!(steps.dns, "ok");
    assert_eq!((steps.tcp, steps.used), ("ok", Some("127.0.0.1".parse().unwrap())));
    assert_eq!(steps.https, "cut");
    assert_eq!(problems(&steps), ["tls", "name"]);

    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    let steps = check_access(&target("console.example.invalid", closed, Some("127.0.0.1"))).await;
    assert_eq!((steps.tcp, steps.https), ("refused", "skipped"));
    let steps = check_access(&target("console.example.invalid", closed, None)).await;
    assert_eq!((steps.tcp, steps.used), ("skipped", None));
}

#[tokio::test]
async fn a_name_that_points_elsewhere_is_reported_when_that_address_does_not_answer() {
    let listener = tokio::net::TcpListener::bind("127.0.0.2:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let steps = check_access(&target("localhost", port, Some("127.0.0.2"))).await;
    assert_eq!((steps.dns, steps.tcp, steps.used), ("other", "ok", Some("127.0.0.2".parse().unwrap())));
    assert!(problems(&steps).contains(&"name"));
}

#[tokio::test]
async fn the_browser_check_may_ask_the_new_installation_only() {
    let ctx = Arc::new(BootstrapContext {
        hub: LifecycleHubState::open_ephemeral("http://127.0.0.1:8022"),
        session: RwLock::new(new_bootstrap_session(BootstrapDefaults::from_env())),
        active_task_seq: std::sync::atomic::AtomicU64::new(0),
        active_task: std::sync::Mutex::new(None),
        checkpoint_path: None,
        checkpoint_io_lock: Arc::new(std::sync::Mutex::new(())),
        test_script_override: None,
    });
    let policy = |r: &Response| r.headers()["content-security-policy"].to_str().unwrap().to_string();
    let before = handle_console_probe(State(Arc::clone(&ctx))).await;
    assert!(policy(&before).contains("connect-src 'none';"));
    *ctx.session.write().unwrap() = finished("https://console.example.com/", &json!({}));
    let after = handle_console_probe(State(ctx)).await;
    assert!(policy(&after).contains("connect-src https://console.example.com:443;"));
    assert_eq!(after.headers()["x-frame-options"], "SAMEORIGIN");
}
