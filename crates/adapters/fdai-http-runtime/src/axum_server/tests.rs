// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::collections::BTreeMap;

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
async fn state_store_survives_a_restart_on_disk() {
    let state_file = std::env::temp_dir().join(format!("fdai_state_{}.json", std::process::id()));
    let _ = fs::remove_file(&state_file);
    let store = RuntimeStateStore::open(Some(state_file.clone()));
    store
        .update_runtime_settings(None, BTreeMap::new(), "u1", "2026-11-24T00:00:00Z")
        .await
        .expect("settings");

    let reloaded = RuntimeStateStore::open(Some(state_file.clone()));
    assert_eq!(reloaded.audit_count().await, 1);
    let kpi = reloaded.kpi_snapshot().await;
    assert_eq!(kpi.get("event_count").and_then(serde_json::Value::as_u64), Some(1));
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
        console_runtime_config_json: Some(String::from("{\"schema_version\":\"fdai.console-runtime.v1\"}")),
    };
    let app = build_axum_router_with_store(cfg, auth, RuntimeStateStore::open(None));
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

    // 3. Wrong bearer token -> 401; valid local session token -> 200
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

#[tokio::test]
async fn live_ontology_reasoning_endpoints_enforce_causality_confounders_and_nonlinear_twin() {
    use crate::auth::{LocalAzureCliProfile, OperatorPrincipal, OperatorPrincipalKind};
    use http_body_util::BodyExt as _;
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;
    use std::collections::BTreeSet;

    let tmp_dir = std::env::temp_dir().join(format!("fdai_spa_ont_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);
    let _ = fs::write(tmp_dir.join("index.html"), "<html>spa</html>");
    for path in [
        "/ontology/causal/intervene",
        "/ontology/causal/counterfactual",
        "/ontology/causal/simulate-feedback",
        "/ontology/temporal/infer",
        "/ontology/temporal/predict-change-risk",
        "/ontology/twin/simulate",
        "/ontology/catalog/validate",
        "/ontology/storage/tiers",
    ] {
        assert!(
            try_serve_static_spa(&tmp_dir, path, "text/html", false, false).is_none(),
            "SPA fallback must not serve HTML for machine-only route {path}"
        );
    }
    let _ = fs::remove_dir_all(&tmp_dir);

    let mut roles = BTreeSet::new();
    roles.insert(OperatorRole::Reader);
    let auth = OperatorAuthenticator::new(AuthMode::LocalAzureCli {
        profile: LocalAzureCliProfile {
            oid: String::from("oid-ont-test"),
            username: String::from("ont@contoso.com"),
            name: Some(String::from("Ontology Verifier")),
            roles: vec![String::from("reader")],
            source: String::from("azure-cli"),
        },
        principal: OperatorPrincipal {
            subject_id: String::from("oid-ont-test"),
            roles,
            principal_kind: OperatorPrincipalKind::Human,
            groups: BTreeSet::new(),
        },
        session_token: String::from("ont-session-secret-0123456789abcdef"),
    });
    let cfg = ServerRuntimeConfig {
        service_id: String::from("core-control-plane"),
        host: String::from("127.0.0.1"),
        port: 0,
        static_dir: None,
        cors_allow_origins: vec![String::from("http://127.0.0.1:5273")],
        console_runtime_config_json: None,
    };
    let app = build_axum_router_with_store(cfg, auth, RuntimeStateStore::open(None));
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
        return;
    };
    let Ok(addr) = listener.local_addr() else { return };
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    });
    let client = Client::builder(TokioExecutor::new()).build_http::<String>();
    let base = format!("http://{addr}");
    let auth_hdr = "Bearer ont-session-secret-0123456789abcdef";

    let cf_body = serde_json::json!({
        "edges": [
            {"from": "traffic_surge", "to": "cpu_load", "weight": 0.9},
            {"from": "traffic_surge", "to": "latency", "weight": 0.8},
            {"from": "cpu_load", "to": "latency", "weight": 0.5}
        ],
        "treatment": "cpu_load",
        "outcome": "latency",
        "do_value": 0.0,
        "observed": {"cpu_load": 1.0, "latency": 1.3}
    });
    let req = hyper::Request::builder()
        .method("POST")
        .uri(format!("{base}/ontology/causal/counterfactual"))
        .header("authorization", auth_hdr)
        .header("content-type", "application/json")
        .body(cf_body.to_string())
        .expect("cf request");
    let resp = client.request(req).await.expect("cf response");
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.expect("cf body").to_bytes();
    let cf_json: serde_json::Value = serde_json::from_slice(&bytes).expect("cf json");
    assert_eq!(cf_json.get("confounder_controlled").and_then(serde_json::Value::as_bool), Some(false));
    assert_eq!(cf_json.get("evidence_grade_cap").and_then(serde_json::Value::as_str), Some("association_only"));

    let mut z_pts = Vec::new();
    let mut x_pts = Vec::new();
    let mut y_pts = Vec::new();
    // Requests load the CPU after one step and slow the answers after two.
    let wave = |t: i64, factor: i64| ((t * t * factor).rem_euclid(97)) as f64 / 97.0;
    for t in 0..120_i64 {
        let z = wave(t, 31);
        let x = wave(t - 1, 31) + 0.3 * wave(t, 17);
        let y = wave(t - 2, 31) + 0.3 * wave(t, 41);
        let ts = 1_700_000_000_000 + t * 60_000;
        z_pts.push(serde_json::json!({"valid_at_ms": ts, "value": z}));
        x_pts.push(serde_json::json!({"valid_at_ms": ts, "value": x}));
        y_pts.push(serde_json::json!({"valid_at_ms": ts, "value": y}));
    }
    let inf_body = serde_json::json!({
        "cause_concept": "cpu_load",
        "effect_concept": "latency",
        "edges": [
            {"from": "traffic_surge", "to": "cpu_load", "weight": 0.9},
            {"from": "traffic_surge", "to": "latency", "weight": 0.9},
            {"from": "cpu_load", "to": "latency", "weight": 0.4}
        ],
        "cause_series": x_pts,
        "effect_series": y_pts,
        "confounders": [{"concept": "traffic_surge", "series": z_pts}]
    });
    let req = hyper::Request::builder()
        .method("POST")
        .uri(format!("{base}/ontology/temporal/infer"))
        .header("authorization", auth_hdr)
        .header("content-type", "application/json")
        .body(inf_body.to_string())
        .expect("infer request");
    let resp = client.request(req).await.expect("infer response");
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.expect("infer body").to_bytes();
    let inf_json: serde_json::Value = serde_json::from_slice(&bytes).expect("infer json");
    assert_eq!(inf_json.get("confounders_evaluated").and_then(serde_json::Value::as_u64), Some(1));
    assert_eq!(inf_json.get("confounder_blocked").and_then(serde_json::Value::as_bool), Some(true));
    assert_eq!(inf_json.get("confounder_controlled").and_then(serde_json::Value::as_bool), Some(false));
    assert_eq!(inf_json.get("evidence_grade").and_then(serde_json::Value::as_str), Some("confounded"));

    let make_twin = |mech: &str| serde_json::json!({
        "edges": [{"from": "load", "to": "latency", "weight": 1.0, "mechanism": mech, "capacity_ceiling": 1.0}],
        "initial_state": {"load": 0.9, "latency": 0.1},
        "branches": [{"branch_id": "b1", "action_type_id": "act.scale", "treatment_node": "load", "do_value": 0.9, "outcome_node": "latency"}],
        "steps": 6,
        "damping": 0.5
    });
    let post_twin = |payload: serde_json::Value| {
        let c = client.clone();
        let url = format!("{base}/ontology/twin/simulate");
        async move {
            let req = hyper::Request::builder()
                .method("POST")
                .uri(url)
                .header("authorization", auth_hdr)
                .header("content-type", "application/json")
                .body(payload.to_string())
                .expect("twin req");
            let resp = c.request(req).await.expect("twin resp");
            let st = resp.status();
            let b = resp.into_body().collect().await.expect("twin body").to_bytes();
            let v: serde_json::Value = serde_json::from_slice(&b).unwrap_or_default();
            (st, v)
        }
    };
    let (st_lin, v_lin) = post_twin(make_twin("linear")).await;
    let (st_kq, v_kq) = post_twin(make_twin("queueing_kingman")).await;
    assert_eq!(st_lin, StatusCode::OK);
    assert_eq!(st_kq, StatusCode::OK);
    let y_lin = v_lin["branches"][0]["predicted_outcome"].as_f64().unwrap_or(0.0);
    let y_kq = v_kq["branches"][0]["predicted_outcome"].as_f64().unwrap_or(0.0);
    assert!(y_kq > y_lin + 0.5, "queueing_kingman near saturation ({y_kq}) must exceed linear ({y_lin})");

    let (st_bad, _) = post_twin(serde_json::json!({"edges": [{"from": "", "to": "latency", "weight": 1.0}], "branches": []})).await;
    assert_eq!(st_bad, StatusCode::BAD_REQUEST);

    srv.abort();
}

#[tokio::test]
async fn service_routes_enforce_auth_and_healthz_reports_metrics() {
    use axum::routing::post;
    use http_body_util::BodyExt as _;
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;

    let cfg = ServerRuntimeConfig::from_env_and_args("test-service", 0, false, &[]);
    let mut env_map = BTreeMap::new();
    env_map.insert(String::from("RUNTIME_ENV"), String::from("dev"));
    env_map.insert(String::from("FDAI_E2E_BEARER"), String::from("test-bearer-secret-token"));
    let auth = OperatorAuthenticator::from_env_map(&env_map, None).expect("auth");
    let routes = Router::new().route("/internal/ping", post(|| async { "pong" }));
    let app = build_axum_router_with_routes(cfg, auth, routes);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let srv = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    let client: Client<hyper_util::client::legacy::connect::HttpConnector, Body> =
        Client::builder(TokioExecutor::new()).build_http();

    let unauth_req = hyper::Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/internal/ping"))
        .body(Body::empty())
        .expect("req");
    let unauth_resp = client.request(unauth_req).await.expect("resp");
    assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

    let auth_req = hyper::Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/internal/ping"))
        .header(header::AUTHORIZATION, "Bearer test-bearer-secret-token")
        .body(Body::empty())
        .expect("req");
    let auth_resp = client.request(auth_req).await.expect("resp");
    assert_eq!(auth_resp.status(), StatusCode::OK);

    let hz_req = hyper::Request::builder()
        .method(Method::GET)
        .uri(format!("http://{addr}/healthz"))
        .body(Body::empty())
        .expect("req");
    let hz_resp = client.request(hz_req).await.expect("resp");
    assert_eq!(hz_resp.status(), StatusCode::OK);
    let hz_bytes = hz_resp.into_body().collect().await.expect("body").to_bytes();
    let hz_json: serde_json::Value = serde_json::from_slice(&hz_bytes).expect("json");
    assert_eq!(hz_json["status"], "ok");
    assert!(hz_json.get("uptime_seconds").and_then(serde_json::Value::as_u64).is_some());
    #[cfg(target_os = "linux")]
    assert!(hz_json.get("rss_mb").and_then(serde_json::Value::as_f64).is_some_and(|v| v > 0.0));

    srv.abort();
}

#[tokio::test]
async fn executor_boundary_rejects_generic_internal_token_and_requires_dedicated_dispatch_token() {
    use axum::routing::post;
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;

    std::env::set_var("FDAI_INTERNAL_SERVICE_TOKEN", "shared-internal-token-0123456789");
    std::env::set_var("FDAI_EXECUTOR_DISPATCH_TOKEN", "thor-dedicated-token-9876543210");

    let cfg = ServerRuntimeConfig::from_env_and_args("isolated-executor", 0, false, &[]);
    let auth = OperatorAuthenticator::from_env_map(&BTreeMap::new(), None).expect("auth");
    let routes = Router::new().route("/internal/executor/execute", post(|| async { "dispatched" }));
    let app = build_axum_router_with_routes(cfg, auth, routes);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let srv = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    let client: Client<hyper_util::client::legacy::connect::HttpConnector, Body> =
        Client::builder(TokioExecutor::new()).build_http();

    let generic_req = hyper::Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/internal/executor/execute"))
        .header("x-fdai-internal-token", "shared-internal-token-0123456789")
        .body(Body::empty())
        .expect("req");
    let generic_resp = client.request(generic_req).await.expect("resp");
    assert_eq!(generic_resp.status(), StatusCode::FORBIDDEN);

    let dedicated_req = hyper::Request::builder()
        .method(Method::POST)
        .uri(format!("http://{addr}/internal/executor/execute"))
        .header("x-fdai-executor-token", "thor-dedicated-token-9876543210")
        .body(Body::empty())
        .expect("req");
    let dedicated_resp = client.request(dedicated_req).await.expect("resp");
    assert_eq!(dedicated_resp.status(), StatusCode::OK);

    srv.abort();
}

/// Only Core lets an observer past the sign-in check, and only on the four `POST` routes whose
/// handler checks the observer's signature.
#[tokio::test]
async fn only_the_signed_observer_routes_of_core_skip_the_sign_in_check() {
    use axum::routing::any;
    use fdai_contracts::aks_outbound_connector::OBSERVER_SIGNED_PATHS;
    use tower::ServiceExt as _;

    let other_paths = [
        "/v1/connector/enrollments",
        "/v1/connector/enrollments/revoke",
        "/v1/connector/status/{cluster_ref}",
        "/v1/connector/render",
        "/v1/connector/runtime/configure",
    ];
    let app = |service_id: &str| {
        let routes = OBSERVER_SIGNED_PATHS
            .iter()
            .chain(&other_paths)
            .fold(Router::new(), |router, path| router.route(path, any(|| async { "handler" })));
        let cfg = ServerRuntimeConfig::from_env_and_args(service_id, 0, false, &[]);
        let auth = OperatorAuthenticator::from_env_map(&BTreeMap::new(), None).expect("auth");
        build_axum_router_with_routes(cfg, auth, routes)
    };
    let status = |app: Router, method: Method, path: String| async move {
        let request = hyper::Request::builder().method(method).uri(path).body(Body::empty());
        app.oneshot(request.expect("request")).await.expect("response").status()
    };

    let core = app("core-control-plane");
    let operator = app("operator-service");
    for path in OBSERVER_SIGNED_PATHS {
        assert_eq!(status(core.clone(), Method::POST, path.into()).await, StatusCode::OK, "{path}");
        let refused = [
            (core.clone(), Method::GET, path.to_string()),
            (core.clone(), Method::PUT, path.to_string()),
            (operator.clone(), Method::POST, path.to_string()),
        ];
        for (app, method, path) in refused {
            assert_eq!(status(app, method, path.clone()).await, StatusCode::UNAUTHORIZED, "{path}");
        }
    }
    for path in other_paths {
        let path = path.replace("{cluster_ref}", "aks-1");
        assert_eq!(status(core.clone(), Method::POST, path.clone()).await, StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn hub_fallback_serves_only_static_spa_and_404s_console_routes() {
    use http_body_util::BodyExt as _;
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;

    let tmp_dir = std::env::temp_dir().join(format!("fdai_hub_fallback_{}", std::process::id()));
    let _ = fs::create_dir_all(tmp_dir.join("assets"));
    let _ = fs::write(tmp_dir.join("index.html"), "<html>hub-spa</html>");
    let _ = fs::write(tmp_dir.join("assets/app.js"), "console.log(1)");
    let cfg = ServerRuntimeConfig {
        service_id: String::from("hub"),
        host: String::from("127.0.0.1"),
        port: 0,
        static_dir: Some(tmp_dir.clone()),
        cors_allow_origins: Vec::new(),
        console_runtime_config_json: None,
    };
    let auth = OperatorAuthenticator::new(AuthMode::FailClosedUnconfigured);
    let app = build_axum_router_with_routes(cfg, auth, Router::new());
    let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else { return };
    let Ok(addr) = listener.local_addr() else { return };
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    });
    let client = Client::builder(TokioExecutor::new()).build_http::<http_body_util::Full<hyper::body::Bytes>>();
    let send = |method: &'static str, path: &'static str, accept: &'static str| {
        let client = client.clone();
        async move {
            let req = hyper::Request::builder()
                .method(method)
                .uri(format!("http://127.0.0.1:{}{path}", addr.port()))
                .header("accept", accept)
                .header("content-type", "application/json")
                .body(http_body_util::Full::new(hyper::body::Bytes::from_static(b"{}")))
                .expect("req");
            let resp = client.request(req).await.expect("resp");
            let status = resp.status();
            let body = resp.into_body().collect().await.map(|c| c.to_bytes().to_vec()).unwrap_or_default();
            (status, String::from_utf8_lossy(&body).to_string())
        }
    };
    let (s, b) = send("GET", "/", "text/html").await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains("hub-spa"));
    let (s, _) = send("GET", "/assets/app.js", "*/*").await;
    assert_eq!(s, StatusCode::OK);
    for (method, path) in [
        ("PUT", "/runtime/settings"),
        ("POST", "/chat/stream"),
        ("GET", "/chat/health"),
        ("GET", "/local-auth/me"),
        ("POST", "/incidents/i1/interventions"),
        ("GET", "/runtime/settings"),
    ] {
        let (s, b) = send(method, path, "application/json").await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{method} {path} -> {b}");
    }
    srv.abort();
    let _ = fs::remove_dir_all(&tmp_dir);
}

/// The service once listed routes that no handler served, and stamped a license state that nothing
/// read. A caller must learn that an unknown write did nothing, and must not see either claim.
#[tokio::test]
async fn an_unserved_write_says_nothing_was_recorded_and_no_route_list_is_published() {
    use http_body_util::BodyExt as _;
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;

    let cfg = ServerRuntimeConfig::from_env_and_args("operator-service", 0, false, &[]);
    let env = BTreeMap::from([
        (String::from("RUNTIME_ENV"), String::from("dev")),
        (String::from("FDAI_E2E_BEARER"), String::from("test-bearer-secret-token")),
    ]);
    let auth = OperatorAuthenticator::from_env_map(&env, None).expect("auth");
    let app = build_axum_router_with_store(cfg, auth, RuntimeStateStore::open(None));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    });
    let client = Client::builder(TokioExecutor::new()).build_http::<String>();
    for (method, path, expected) in [
        ("POST", "/access-grants/request-1/decision", StatusCode::NOT_IMPLEMENTED),
        ("GET", "/migrated/routes", StatusCode::NOT_FOUND),
        ("GET", "/routes", StatusCode::NOT_FOUND),
        ("GET", "/auth/me", StatusCode::OK),
    ] {
        let req = hyper::Request::builder()
            .method(method)
            .uri(format!("http://{addr}{path}"))
            .header("authorization", "Bearer test-bearer-secret-token")
            .header("content-type", "application/json")
            .body(if method == "POST" { String::from("{}") } else { String::new() })
            .expect("req");
        let resp = client.request(req).await.expect("resp");
        assert_eq!(resp.status(), expected, "{method} {path}");
        assert!(!resp.headers().contains_key("x-fdai-entitlement"), "{method} {path}");
        let bytes = resp.into_body().collect().await.expect("body").to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        if expected == StatusCode::NOT_IMPLEMENTED {
            assert_eq!(body["recorded"], false);
            assert_eq!(body["error"]["code"], "write_not_implemented");
        }
    }
    srv.abort();
}

/// An approver decides on actions. Only an owner changes the operating policy.
#[tokio::test]
async fn an_approver_cannot_change_the_operating_policy_and_an_owner_can() {
    use crate::base64::engine::general_purpose::STANDARD;
    use crate::base64::Engine as _;
    use hyper_util::client::legacy::Client;
    use hyper_util::rt::TokioExecutor;

    let secret = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let env = BTreeMap::from([
        (String::from("FDAI_ENTRA_TENANT_ID"), String::from("t-1")),
        (String::from("FDAI_API_AUDIENCE"), String::from("api://app-1")),
        (String::from("FDAI_EASY_AUTH_ASSERTION_KEY"), String::from(secret)),
    ]);
    let auth = OperatorAuthenticator::from_env_map(&env, None).expect("auth");
    let store = RuntimeStateStore::open(None);
    let cfg = ServerRuntimeConfig::from_env_and_args("operator-service", 0, false, &[]);
    let app = build_axum_router_with_store(cfg, auth, store.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    });
    let client = Client::builder(TokioExecutor::new()).build_http::<String>();
    for (role, expected, saved) in [
        ("Reader", StatusCode::FORBIDDEN, 0),
        ("Approver", StatusCode::FORBIDDEN, 0),
        ("Owner", StatusCode::OK, 1),
    ] {
        let principal = serde_json::json!({
            "auth_typ": "aad",
            "claims": [{"typ": "oid", "val": format!("oid-{role}")}, {"typ": "roles", "val": role}]
        });
        let token = crate::auth::mint_easy_auth_assertion_jwt(
            secret,
            &STANDARD.encode(principal.to_string()),
            None,
            None,
            None,
        )
        .expect("token");
        let before = store.runtime_settings_snapshot().await.revision;
        let req = hyper::Request::builder()
            .method("PUT")
            .uri(format!("http://{addr}/runtime/settings"))
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(String::from(r#"{"changes":{"autonomy_default":"shadow"}}"#))
            .expect("req");
        let resp = client.request(req).await.expect("resp");
        assert_eq!(resp.status(), expected, "{role}");
        let after = store.runtime_settings_snapshot().await.revision;
        assert_eq!(after - before, saved, "{role}");
    }
    srv.abort();
}

/// A question that FDAI repeats has no person, so the purpose opens the chat and nothing else.
#[test]
fn a_repeated_question_opens_only_the_chat_and_only_with_the_service_token() {
    std::env::set_var("FDAI_INTERNAL_SERVICE_TOKEN", "shared-internal-token-0123456789");
    let headers = |pairs: &[(&'static str, &'static str)]| {
        let mut map = axum::http::HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_static(value));
        }
        map
    };
    let token = ("x-fdai-internal-token", "shared-internal-token-0123456789");
    let good = headers(&[token, crate::SCHEDULED_QUESTION]);
    let reader = scheduled_question_reader("POST", "/chat/stream", &good).expect("reader");
    assert_eq!(reader.principal.roles, std::collections::BTreeSet::from([crate::OperatorRole::Reader]));
    assert!(reader.username.is_none());
    for (method, path) in [("GET", "/chat/stream"), ("POST", "/chat/stream/x"), ("POST", "/approvals"), ("POST", "/internal/ping")] {
        assert!(scheduled_question_reader(method, path, &good).is_none(), "{method} {path}");
    }
    for wrong in [
        headers(&[token]),
        headers(&[crate::SCHEDULED_QUESTION]),
        headers(&[token, crate::SCHEDULED_REPORT]),
        headers(&[("x-fdai-internal-token", "another-token-0123456789"), crate::SCHEDULED_QUESTION]),
        headers(&[token, crate::SCHEDULED_QUESTION, ("authorization", "Bearer x")]),
    ] {
        assert!(scheduled_question_reader("POST", "/chat/stream", &wrong).is_none());
    }
}
