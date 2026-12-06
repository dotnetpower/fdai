
use super::*;
use crate::auth::{AuthMode, OperatorAuthenticator};
use crate::state_store::RuntimeStateStore;

#[test]
fn rejects_wildcard_cors_and_percent_encoded_traversal() {
    let cfg = ServerRuntimeConfig {
        service_id: String::from("operator-service"),
        host: String::from("127.0.0.1"),
        port: 8010,
        static_dir: None,
        cors_allow_origins: vec![String::from("*")],
        entitlement_notice: String::from("not-activated"),
        console_runtime_config_json: None,
    };
    assert!(cfg.validate().is_err());

    let tmp_dir = std::env::temp_dir().join(format!("fdai_spa_sec_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let _ = fs::write(tmp_dir.join("index.html"), "<html>ok</html>");
    assert!(try_serve_static_spa(&tmp_dir, "/%2e%2e/etc/passwd", "text/html", false, false).is_none());
    assert!(try_serve_static_spa(&tmp_dir, "/overview", "text/html", false, false).is_some());
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn state_store_enforces_idempotency_conflict_and_disk_persistence() {
    let state_file = std::env::temp_dir().join(format!("fdai_state_{}.json", std::process::id()));
    let _ = fs::remove_file(&state_file);
    let store = RuntimeStateStore::open(Some(state_file.clone()));
    let r1 = store.record_intervention("k1", 100, "corr-1", "incident.intervene", "u1", "2026-11-24T00:00:00Z").await;
    assert!(matches!(r1, IdempotencyOutcome::Created(_)));
    let r2 = store.record_intervention("k1", 100, "corr-1", "incident.intervene", "u1", "2026-11-24T00:00:00Z").await;
    assert!(matches!(r2, IdempotencyOutcome::Replayed(_)));
    let r3 = store.record_intervention("k1", 999, "corr-1", "incident.intervene", "u1", "2026-11-24T00:00:00Z").await;
    assert!(matches!(r3, IdempotencyOutcome::Conflict));

    let reloaded = RuntimeStateStore::open(Some(state_file.clone()));
    assert_eq!(reloaded.audit_count().await, 1);
    let kpi = reloaded.kpi_snapshot().await;
    assert_eq!(kpi.get("event_count").and_then(serde_json::Value::as_u64), Some(1));
    let _ = build_axum_router_with_store(
        ServerRuntimeConfig::from_env_and_args("op", 8010, false, &[]),
        CompatRouter::new(),
        OperatorAuthenticator::new(AuthMode::FailClosedUnconfigured),
        reloaded,
    );
    let _ = fs::remove_file(&state_file);
}

#[tokio::test]
async fn local_cli_mode_enforces_origin_and_session_token_over_live_axum() {
    use crate::auth::{LocalAzureCliProfile, OperatorPrincipal, OperatorPrincipalKind};
    use http_body_util::BodyExt as _;
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;
    use std::collections::BTreeSet;

    let mut roles = BTreeSet::new();
    roles.insert(OperatorRole::Contributor);
    let auth = OperatorAuthenticator::new(AuthMode::LocalAzureCli {
        profile: LocalAzureCliProfile {
            oid: String::from("oid-cli-live"),
            username: String::from("cli@contoso.com"),
            name: Some(String::from("CLI User")),
            roles: vec![String::from("contributor")],
            source: String::from("azure-cli"),
        },
        principal: OperatorPrincipal {
            subject_id: String::from("oid-cli-live"),
            roles,
            principal_kind: OperatorPrincipalKind::Human,
            groups: BTreeSet::new(),
        },
        session_token: String::from("live-cli-session-secret-0123456789abcdef"),
    });
    let cfg = ServerRuntimeConfig {
        service_id: String::from("operator-service"),
        host: String::from("127.0.0.1"),
        port: 0,
        static_dir: None,
        cors_allow_origins: vec![String::from("http://127.0.0.1:5273")],
        entitlement_notice: String::from("not-activated"),
        console_runtime_config_json: Some(String::from("{\"schema_version\":\"fdai.console-runtime.v1\"}")),
    };
    let app = build_axum_router_with_store(cfg, CompatRouter::new(), auth, RuntimeStateStore::open(None));
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
        return;
    };
    let Ok(addr) = listener.local_addr() else { return };
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    });

    let client = Client::builder(TokioExecutor::new()).build_http::<String>();
    let base = format!("http://{addr}");

    // 1. Disallowed origin MUST be rejected with 403 by LoopbackOnly guard
    if let Ok(req) = hyper::Request::builder()
        .uri(format!("{base}/local-auth/me"))
        .header("origin", "https://evil.example")
        .body(String::new())
    {
        if let Ok(resp) = client.request(req).await {
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        }
    }

    // 2. Allowed origin receives X-FDAI-Local-Session token
    let mut issued_tok = String::new();
    if let Ok(req) = hyper::Request::builder()
        .uri(format!("{base}/local-auth/me"))
        .header("origin", "http://127.0.0.1:5273")
        .body(String::new())
    {
        if let Ok(resp) = client.request(req).await {
            assert_eq!(resp.status(), StatusCode::OK);
            if let Some(h) = resp.headers().get("x-fdai-local-session").and_then(|v| v.to_str().ok()) {
                issued_tok = h.to_string();
            }
        }
    }
    assert_eq!(issued_tok, "live-cli-session-secret-0123456789abcdef");

    // 3. Wrong bearer token -> 401; valid local session token -> 200 + X-FDAI-Entitlement
    if let Ok(req) = hyper::Request::builder()
        .uri(format!("{base}/kpi"))
        .header("authorization", "Bearer wrong-token")
        .body(String::new())
    {
        if let Ok(resp) = client.request(req).await {
            assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        }
    }
    if let Ok(req) = hyper::Request::builder()
        .uri(format!("{base}/kpi"))
        .header("authorization", format!("Bearer {issued_tok}"))
        .body(String::new())
    {
        if let Ok(resp) = client.request(req).await {
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(
                resp.headers().get("x-fdai-entitlement").and_then(|v| v.to_str().ok()),
                Some("not-activated")
            );
        }
    }

    // 4. Dynamic /fdai-config.js runtime overlay works
    if let Ok(req) = hyper::Request::builder()
        .uri(format!("{base}/fdai-config.js"))
        .body(String::new())
    {
        if let Ok(resp) = client.request(req).await {
            assert_eq!(resp.status(), StatusCode::OK);
            if let Ok(collected) = resp.into_body().collect().await {
                let js = String::from_utf8_lossy(&collected.to_bytes()).to_string();
                assert!(js.contains("fdai.console-runtime.v1"));
            }
        }
    }

    srv.abort();
}
