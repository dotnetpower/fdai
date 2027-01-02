// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_serverruntimeconfig` split from `axum_server`.

#[allow(unused_imports)]
use super::*;


pub(super) const MAX_INTERVENTION_BODY_BYTES: usize = 16_384;
/// Room for several series of a week in five-minute steps.
pub(super) const MAX_TEMPORAL_BODY_BYTES: usize = 1024 * 1024;
pub(super) const MAX_CHAT_BODY_BYTES: usize = 131_072;
pub(super) const MAX_QUESTION_FORM_CONCURRENCY: usize = 16;
pub(super) const MAX_GENERAL_BODY_BYTES: usize = 1_048_576;
pub(super) const MAX_CONCURRENT_SSE_STREAMS: usize = 128;

pub(super) const DEFAULT_LOOPBACK_ORIGINS: [&str; 16] = [
    "http://127.0.0.1:5273",
    "http://localhost:5273",
    "http://127.0.0.1:8010",
    "http://localhost:8010",
    "http://[::1]:5273",
    "http://[::1]:8010",
    "http://127.0.0.1:8021",
    "http://localhost:8021",
    "http://127.0.0.1:8022",
    "http://localhost:8022",
    "http://127.0.0.1:8090",
    "http://localhost:8090",
    "http://127.0.0.1:8091",
    "http://localhost:8091",
    "http://127.0.0.1:5173",
    "http://localhost:5173",
];

#[derive(Clone, Debug)]
pub struct ServerRuntimeConfig {
    pub service_id: String,
    pub host: String,
    pub port: u16,
    pub static_dir: Option<PathBuf>,
    pub cors_allow_origins: Vec<String>,
    pub console_runtime_config_json: Option<String>,
}

impl ServerRuntimeConfig {
    #[must_use]
    pub fn from_env_and_args(
        service_id: &str,
        default_port: u16,
        serves_console_spa: bool,
        args: &[String],
    ) -> Self {
        let mut host = match service_id {
            "release-hub" => std::env::var("FDAI_RELEASE_HUB_HOST")
                .or_else(|_| std::env::var("HOST"))
                .unwrap_or_else(|_| String::from("127.0.0.1")),
            "hub" => std::env::var("FDAI_LIFECYCLE_HUB_HOST")
                .or_else(|_| std::env::var("HOST"))
                .unwrap_or_else(|_| String::from("127.0.0.1")),
            "core-control-plane" => std::env::var("FDAI_CORE_CONTROL_PLANE_HOST")
                .or_else(|_| std::env::var("HOST"))
                .unwrap_or_else(|_| String::from("127.0.0.1")),
            "isolated-executor" => std::env::var("FDAI_ISOLATED_EXECUTOR_HOST")
                .or_else(|_| std::env::var("HOST"))
                .unwrap_or_else(|_| String::from("127.0.0.1")),
            "document-ingestion-api" => std::env::var("FDAI_DOCUMENT_INGESTION_API_HOST")
                .or_else(|_| std::env::var("HOST"))
                .unwrap_or_else(|_| String::from("127.0.0.1")),
            "document-processing-worker" => std::env::var("FDAI_DOCUMENT_PROCESSING_WORKER_HOST")
                .or_else(|_| std::env::var("HOST"))
                .unwrap_or_else(|_| String::from("127.0.0.1")),
            "system-knowledge-service" => std::env::var("FDAI_SYSTEM_KNOWLEDGE_SERVICE_HOST")
                .or_else(|_| std::env::var("HOST"))
                .unwrap_or_else(|_| String::from("127.0.0.1")),
            _ => std::env::var("FDAI_OPERATOR_SERVICE_HOST")
                .or_else(|_| std::env::var("HOST"))
                .unwrap_or_else(|_| String::from("127.0.0.1")),
        };
        let mut port = match service_id {
            "release-hub" => std::env::var("FDAI_RELEASE_HUB_PORT")
                .or_else(|_| std::env::var("PORT"))
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default_port),
            "hub" => std::env::var("FDAI_LIFECYCLE_HUB_PORT")
                .or_else(|_| std::env::var("PORT"))
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default_port),
            "core-control-plane" => std::env::var("FDAI_CORE_CONTROL_PLANE_PORT")
                .or_else(|_| std::env::var("PORT"))
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default_port),
            "isolated-executor" => std::env::var("FDAI_ISOLATED_EXECUTOR_PORT")
                .or_else(|_| std::env::var("PORT"))
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default_port),
            "document-ingestion-api" => std::env::var("FDAI_DOCUMENT_INGESTION_API_PORT")
                .or_else(|_| std::env::var("PORT"))
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default_port),
            "document-processing-worker" => std::env::var("FDAI_DOCUMENT_PROCESSING_WORKER_PORT")
                .or_else(|_| std::env::var("PORT"))
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default_port),
            "system-knowledge-service" => std::env::var("FDAI_SYSTEM_KNOWLEDGE_SERVICE_PORT")
                .or_else(|_| std::env::var("PORT"))
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default_port),
            _ => std::env::var("FDAI_OPERATOR_SERVICE_PORT")
                .or_else(|_| std::env::var("FDAI_E2E_OPERATOR_API_PORT"))
                .or_else(|_| std::env::var("PORT"))
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default_port),
        };
        let mut static_dir = match service_id {
            "release-hub" => std::env::var("FDAI_RELEASE_HUB_STATIC_DIR")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from),
            "hub" => std::env::var("FDAI_LIFECYCLE_HUB_STATIC_DIR")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from),
            _ => std::env::var("FDAI_CONSOLE_STATIC_DIR")
                .or_else(|_| std::env::var("FDAI_CONSOLE_DIST_DIR"))
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from),
        };
        let mut idx = 0_usize;
        while idx < args.len() {
            match args[idx].as_str() {
                "--host" if idx + 1 < args.len() => {
                    host.clone_from(&args[idx + 1]);
                    idx += 2;
                }
                "--port" if idx + 1 < args.len() => {
                    if let Ok(p) = args[idx + 1].parse::<u16>() {
                        port = p;
                    }
                    idx += 2;
                }
                "--static-dir" if idx + 1 < args.len() => {
                    static_dir = Some(PathBuf::from(&args[idx + 1]));
                    idx += 2;
                }
                _ => idx += 1,
            }
        }
        if static_dir.is_none() && serves_console_spa {
            static_dir = locate_default_spa_dist(service_id);
        }
        let raw_cors = std::env::var("FDAI_OPERATOR_API_CORS_ALLOW_ORIGINS").unwrap_or_default();
        let mut cors_allow_origins: Vec<String> = raw_cors
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if cors_allow_origins.is_empty() {
            cors_allow_origins = DEFAULT_LOOPBACK_ORIGINS.iter().map(|s| String::from(*s)).collect();
        }
        let self_origin = format!("http://{host}:{port}");
        if !cors_allow_origins.contains(&self_origin) {
            cors_allow_origins.push(self_origin);
        }
        if matches!(host.as_str(), "127.0.0.1" | "localhost" | "0.0.0.0" | "::1") {
            for loopback in [format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")] {
                if !cors_allow_origins.contains(&loopback) {
                    cors_allow_origins.push(loopback);
                }
            }
        }
        let console_runtime_config_json = std::env::var("FDAI_CONSOLE_RUNTIME_CONFIG_JSON")
            .ok()
            .filter(|s| !s.trim().is_empty());
        Self {
            service_id: service_id.to_string(),
            host,
            port,
            static_dir,
            cors_allow_origins,
            console_runtime_config_json,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.cors_allow_origins.iter().any(|o| o == "*") {
            return Err(String::from(
                "FDAI_OPERATOR_API_CORS_ALLOW_ORIGINS MUST NOT contain a wildcard origin",
            ));
        }
        if self.service_id == "hub" && !is_loopback_bind_host(&self.host) {
            let policy = crate::hub_security::HubRemotePolicy::from_env("hub");
            let remote_auth_ready = policy.tenant_id.is_some()
                && policy.audience.is_some()
                && !policy.allowed_hosts.is_empty();
            let runtime_env = std::env::var("RUNTIME_ENV")
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            let dev_non_loopback_opt_in = runtime_env == "dev"
                && std::env::var("FDAI_HUB_ALLOW_UNAUTHENTICATED_NON_LOOPBACK")
                    .ok()
                    .is_some_and(|v| {
                        matches!(
                            v.trim().to_ascii_lowercase().as_str(),
                            "1" | "true" | "yes"
                        )
                    });
            if !remote_auth_ready && !dev_non_loopback_opt_in {
                return Err(String::from(
                    "Lifecycle Hub refuses non-loopback bind without configured remote Entra authentication (FDAI_ENTRA_TENANT_ID, FDAI_API_AUDIENCE, and FDAI_HUB_REMOTE_ORIGIN/FDAI_HUB_ALLOWED_HOSTS)",
                ));
            }
        }
        Ok(())
    }
}

fn is_loopback_bind_host(host: &str) -> bool {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    trimmed.eq_ignore_ascii_case("localhost")
        || trimmed == "127.0.0.1"
        || trimmed == "::1"
        || trimmed
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

pub(super) fn locate_default_spa_dist(service_id: &str) -> Option<PathBuf> {
    let rel_candidates: &[&str] = match service_id {
        "hub" => &[
            "lifecycle_rs/hub/ui/dist",
            "../../lifecycle_rs/hub/ui/dist",
            "console/dist",
        ],
        "release-hub" => &[
            "lifecycle_rs/release-hub/ui/dist",
            "../../lifecycle_rs/release-hub/ui/dist",
            "console/dist",
        ],
        _ => &[
            "console/dist",
            "../../console/dist",
            "../console/dist",
            "../../../console/dist",
        ],
    };
    let mut bases = vec![std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            bases.push(exe_dir.to_path_buf());
        }
    }
    for base in &bases {
        for rel in rel_candidates {
            let cand = base.join(rel);
            if cand.join("index.html").is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub(super) fn canonical_causal_graph_digest(g: &crate::causal_ontology::CausalGraph) -> String {
    let mut edges: Vec<serde_json::Value> = g
        .edges
        .iter()
        .map(|e| {
            let mut inh = e.unless_inhibitors.clone();
            inh.sort();
            serde_json::json!({
                "from": e.from,
                "to": e.to,
                "weight": format!("{:.6}", e.weight),
                "unless": inh
            })
        })
        .collect();
    edges.sort_by_key(std::string::ToString::to_string);
    fdai_domain_core::ontology_catalog::canonical_json_digest(&serde_json::Value::Array(edges))
}

/// Service-supplied check for the generic dispatcher. It runs after the caller is authenticated and
/// before any handler, receives the method and path, and returns a response to refuse the request.
pub type RouteGuard = Arc<dyn Fn(&Method, &str) -> Option<Response> + Send + Sync>;

#[derive(Clone)]
pub(super) struct AppState {
    pub(super) route_guard: Option<RouteGuard>,
    pub(super) cfg: ServerRuntimeConfig,
    pub(super) authenticator: OperatorAuthenticator,
    pub(super) store: RuntimeStateStore,
    pub(super) infra: crate::live_infra::LiveInfraHandle,
    pub(super) started_at: std::time::Instant,
    pub(super) active_sse_leases: Arc<AtomicUsize>,
    pub(super) requests_total: Arc<AtomicUsize>,
    pub(super) causal_inferences_total: Arc<AtomicUsize>,
}

pub(super) fn read_process_rss_mb() -> Option<f64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: f64 = rest.split_whitespace().next()?.parse().ok()?;
            if kb.is_finite() && kb > 0.0 {
                return Some((kb / 1024.0 * 10.0).round() / 10.0);
            }
        }
    }
    None
}

fn ct_header_matches_env(headers: &HeaderMap, env_key: &str, header_name: &str, min_len: usize) -> bool {
    use subtle::ConstantTimeEq as _;
    let Ok(expected) = std::env::var(env_key) else {
        return false;
    };
    let expected = expected.trim();
    if expected.len() < min_len {
        return false;
    }
    let Some(provided) = headers
        .get(header_name)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    else {
        return false;
    };
    if provided.len() != expected.len() {
        return false;
    }
    bool::from(provided.as_bytes().ct_eq(expected.as_bytes()))
}

fn is_executor_authority_boundary(service_id: &str, path: &str) -> bool {
    service_id == "isolated-executor" || path.starts_with("/internal/executor/")
}

/// Header and value that the scheduler of the Console adds when it reads the facts of a scheduled report.
/// Several forwarders attach the service token to whatever they pass on. The token alone therefore proves
/// nothing about the purpose, and no forwarder adds or copies this header.
pub const SCHEDULED_REPORT: (&str, &str) = ("x-fdai-purpose", "scheduled-report");

/// Whether the scheduler of this installation asks for the facts of a report. It proves no person, so a
/// handler that shows names may accept it only for that report.
#[must_use]
pub fn is_scheduled_report(headers: &HeaderMap) -> bool {
    !headers.contains_key(header::AUTHORIZATION)
        && headers.get(SCHEDULED_REPORT.0).is_some_and(|v| v == SCHEDULED_REPORT.1)
        && verify_internal_service_token(headers)
}

/// Header and value that the Console adds when it repeats a question for a person who set that up. The
/// Console checks before each run that this person may still use FDAI.
pub const SCHEDULED_QUESTION: (&str, &str) = ("x-fdai-purpose", "scheduled-question");

/// What a repeated question may call. Each of them only lets a model read what the Console sends.
const SCHEDULED_QUESTION_PATHS: [&str; 7] =
    ["/chat/evidence-plan", "/chat/next-reads", "/chat/number-reading", "/chat/image-reading", "/chat/result-change", "/chat/procedure-score", "/chat/stream"];

/// The reader that stands for a repeated question. It proves no person, so it opens the chat paths above and
/// nothing else, and only with the service token of this installation.
pub(super) fn scheduled_question_reader(method: &str, path: &str, headers: &HeaderMap) -> Option<VerifiedOperatorIdentity> {
    let is_one = method == "POST"
        && SCHEDULED_QUESTION_PATHS.contains(&path)
        && !headers.contains_key(header::AUTHORIZATION)
        && headers.get(SCHEDULED_QUESTION.0).is_some_and(|v| v == SCHEDULED_QUESTION.1)
        && verify_internal_service_token(headers);
    is_one.then(|| VerifiedOperatorIdentity {
        principal: crate::auth::OperatorPrincipal {
            subject_id: String::from("service:scheduled-question"),
            roles: std::collections::BTreeSet::from([OperatorRole::Reader]),
            principal_kind: crate::auth::OperatorPrincipalKind::Workload,
            groups: std::collections::BTreeSet::new(),
        },
        username: None,
        authorized_party: None,
        authenticated_via_credential: true,
    })
}

fn verify_internal_service_token(headers: &HeaderMap) -> bool {
    ct_header_matches_env(headers, "FDAI_INTERNAL_SERVICE_TOKEN", "x-fdai-internal-token", 16)
        || ct_header_matches_env(headers, "FDAI_OPERATOR_CONTROL_TOKEN", "x-fdai-operator-token", 16)
}

fn verify_executor_dispatch_token(headers: &HeaderMap) -> bool {
    ct_header_matches_env(headers, "FDAI_EXECUTOR_DISPATCH_TOKEN", "x-fdai-executor-token", 16)
}

/// An observer in another cluster has no Entra token. Its handler checks the observer's signature on
/// the exact body and refuses everything while no key is configured.
fn is_observer_signed_route(service_id: &str, method: &Method, path: &str) -> bool {
    service_id == "core-control-plane"
        && method == Method::POST
        && fdai_contracts::aks_outbound_connector::OBSERVER_SIGNED_PATHS.contains(&path)
}

async fn enforce_service_route_auth(
    State(state): State<AppState>,
    mut req: Request,
    next: axum::middleware::Next,
) -> Response {
    let method = req.method().clone();
    let path = req.uri().path();
    if method == Method::OPTIONS || matches!(path, "/healthz" | "/readyz" | "/metrics") {
        return next.run(req).await;
    }
    if matches!(state.cfg.service_id.as_str(), "hub" | "release-hub") {
        // Lifecycle Hub and Release Hub enforce their own fail-closed `check_trusted_host` +
        // `enforce_hub_remote_auth` middleware on service routes, distinguishing local loopback
        // bootstrap, public read-only catalog/install endpoints, and remote Entra JWT auth.
        return next.run(req).await;
    }
    if is_observer_signed_route(&state.cfg.service_id, &method, path) {
        return next.run(req).await;
    }
    if is_executor_authority_boundary(&state.cfg.service_id, path) {
        if verify_executor_dispatch_token(req.headers()) {
            return next.run(req).await;
        }
        // A person approves through the core service, which checks the recorded request. A signed-in
        // user must not reach the executor directly and name the approver in the body.
        if !matches!(method, Method::GET | Method::HEAD) {
            let body = serde_json::json!({"error": {
                "status": 403,
                "code": "executor_dispatch_token_required",
                "message": "Only the core service can dispatch to the executor."
            }});
            return json_api_response(StatusCode::FORBIDDEN, &body, &[], false);
        }
    } else if verify_internal_service_token(req.headers()) {
        return next.run(req).await;
    }
    let auth_header = header_str(req.headers(), header::AUTHORIZATION);
    let required_roles = if method == Method::GET || method == Method::HEAD {
        READER_ROLES.as_slice()
    } else if path == "/ocr/extract"
        || path == "/internal/executor/dry-run"
        || path.starts_with("/documents/")
        || path.starts_with("/knowledge/")
    {
        CONTRIBUTOR_ROLES.as_slice()
    } else {
        APPROVAL_ROLES.as_slice()
    };
    match state.authenticator.require_any(auth_header, required_roles).await {
        Ok(identity) => {
            // Handlers that record who acted read the identity from here, never from the body.
            req.extensions_mut().insert(identity);
            next.run(req).await
        }
        Err(err) => auth_error_response(&err),
    }
}

pub(super) struct SseLeaseGuard {
    pub(super) leases: Arc<AtomicUsize>,
}

impl Drop for SseLeaseGuard {
    fn drop(&mut self) {
        self.leases.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn build_axum_router(
    cfg: ServerRuntimeConfig,
    authenticator: OperatorAuthenticator,
) -> Router {
    let store = RuntimeStateStore::open_from_env();
    build_axum_router_with_store(cfg, authenticator, store)
}

pub fn build_axum_router_with_store(
    cfg: ServerRuntimeConfig,
    authenticator: OperatorAuthenticator,
    store: RuntimeStateStore,
) -> Router {
    let infra = crate::live_infra::LiveInfraHandle::from_env();
    build_axum_router_with_store_and_infra(cfg, authenticator, store, infra)
}

pub fn build_axum_router_with_routes(
    cfg: ServerRuntimeConfig,
    authenticator: OperatorAuthenticator,
    service_routes: Router,
) -> Router {
    build_axum_router_with_routes_and_guard(cfg, authenticator, service_routes, None)
}

pub fn build_axum_router_with_routes_and_guard(
    cfg: ServerRuntimeConfig,
    authenticator: OperatorAuthenticator,
    service_routes: Router,
    route_guard: Option<RouteGuard>,
) -> Router {
    let store = RuntimeStateStore::open_from_env();
    let infra = crate::live_infra::LiveInfraHandle::from_env();
    build_axum_router_with_store_infra_and_routes(
        cfg,
        authenticator,
        store,
        infra,
        Some(service_routes),
        route_guard,
    )
}

/// Like [`build_axum_router_with_store`], with a database that the caller chose.
pub fn build_axum_router_with_store_and_infra(
    cfg: ServerRuntimeConfig,
    authenticator: OperatorAuthenticator,
    store: RuntimeStateStore,
    infra: crate::live_infra::LiveInfraHandle,
) -> Router {
    build_axum_router_with_store_infra_and_routes(
        cfg,
        authenticator,
        store,
        infra,
        None,
        None,
    )
}

pub(super) fn build_axum_router_with_store_infra_and_routes(
    cfg: ServerRuntimeConfig,
    authenticator: OperatorAuthenticator,
    store: RuntimeStateStore,
    infra: crate::live_infra::LiveInfraHandle,
    service_routes: Option<Router>,
    route_guard: Option<RouteGuard>,
) -> Router {
    let cors_layer = build_cors_layer(&cfg.cors_allow_origins);
    let state = AppState {
        route_guard,
        cfg,
        authenticator,
        store,
        infra,
        started_at: std::time::Instant::now(),
        active_sse_leases: Arc::new(AtomicUsize::new(0)),
        requests_total: Arc::new(AtomicUsize::new(0)),
        causal_inferences_total: Arc::new(AtomicUsize::new(0)),
    };
    // W2-6: Lifecycle Hub owns every API route itself (behind its host/RBAC/CSRF guard). Its
    // fallback must never reach the generic console dispatcher (`/runtime/settings`,
    // `/chat/stream`, ...), so it only serves the static SPA bundle and returns 404 otherwise.
    let fallback_app = if state.cfg.service_id == "hub" {
        Router::new()
            .fallback(hub_static_only_fallback)
            .with_state(state.clone())
    } else {
        Router::new()
            .fallback(dispatch_axum_request)
            .with_state(state.clone())
    };
    if let Some(routes) = service_routes {
        let guarded_routes = routes.layer(axum::middleware::from_fn_with_state(
            state,
            enforce_service_route_auth,
        ));
        Router::new()
            .merge(guarded_routes)
            .fallback_service(fallback_app)
            .layer(cors_layer)
    } else {
        fallback_app.layer(cors_layer)
    }
}

/// Static-only fallback for the Lifecycle Hub service: serves the embedded/static SPA assets for
/// GET/HEAD and returns a JSON 404 for every other path or method.
pub(super) async fn hub_static_only_fallback(State(state): State<AppState>, req: Request) -> Response {
    let method = req.method().clone();
    let raw_path = req.uri().path().to_string();
    let head_only = method == Method::HEAD;
    if matches!(method, Method::GET | Method::HEAD) {
        if let Some(ref sdir) = state.cfg.static_dir {
            let accept = header_str(req.headers(), header::ACCEPT).unwrap_or("");
            let explicit_api = raw_path == "/api" || raw_path.starts_with("/api/");
            if let Some(resp) = try_serve_static_spa(sdir, &raw_path, accept, explicit_api, head_only) {
                return resp;
            }
        }
    }
    let err = serde_json::json!({"error": "not_found"});
    json_api_response(StatusCode::NOT_FOUND, &err, &[], head_only)
}

pub async fn serve_axum_http_with_routes(
    cfg: ServerRuntimeConfig,
    service_routes: Router,
) -> Result<u16, String> {
    serve_axum_http_with_routes_and_guard(cfg, service_routes, None).await
}

pub async fn serve_axum_http_with_routes_and_guard(
    cfg: ServerRuntimeConfig,
    service_routes: Router,
    route_guard: Option<RouteGuard>,
) -> Result<u16, String> {
    serve_axum_http_inner(cfg, Some(service_routes), route_guard).await
}

pub(super) fn build_cors_layer(origins: &[String]) -> CorsLayer {
    let parsed_origins: Vec<HeaderValue> = origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(parsed_origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::PATCH,
            Method::HEAD,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            HeaderName::from_static("idempotency-key"),
            HeaderName::from_static("if-match"),
            HeaderName::from_static("if-none-match"),
            HeaderName::from_static("last-event-id"),
            HeaderName::from_static("x-correlation-id"),
            HeaderName::from_static("x-fdai-installation-id"),
            HeaderName::from_static("x-fdai-customer-principal"),
            HeaderName::from_static("x-fdai-distribution-grant"),
            HeaderName::from_static("x-fdai-installed-release-id"),
        ])
        .expose_headers([
            header::ETAG,
            HeaderName::from_static("docker-distribution-api-version"),
            HeaderName::from_static("docker-content-digest"),
            HeaderName::from_static("x-fdai-artifact-sha256"),
            HeaderName::from_static("x-fdai-expected-rows"),
            HeaderName::from_static("x-fdai-export-key-id"),
            HeaderName::from_static("x-fdai-export-signature"),
            HeaderName::from_static("x-fdai-grant-scope-digest"),
            HeaderName::from_static("x-fdai-grant-scope-signature"),
            HeaderName::from_static("x-fdai-included-rows"),
            HeaderName::from_static("x-fdai-local-session"),
            HeaderName::from_static("x-fdai-recovery-only"),
            HeaderName::from_static("x-fdai-revision"),
        ])
        .max_age(Duration::from_secs(600))
}

pub async fn serve_axum_http(
    cfg: ServerRuntimeConfig,
) -> Result<u16, String> {
    serve_axum_http_inner(cfg, None, None).await
}

pub(super) async fn serve_axum_http_inner(
    cfg: ServerRuntimeConfig,
    service_routes: Option<Router>,
    route_guard: Option<RouteGuard>,
) -> Result<u16, String> {
    cfg.validate()?;
    let authenticator = OperatorAuthenticator::from_env()?;
    let bind_target = if cfg.host.contains(':') && !cfg.host.starts_with('[') {
        format!("[{}]:{}", cfg.host, cfg.port)
    } else {
        format!("{}:{}", cfg.host, cfg.port)
    };
    let listener = tokio::net::TcpListener::bind(&bind_target)
        .await
        .map_err(|e| format!("axum bind {bind_target} failed: {e}"))?;
    let local_addr = listener.local_addr().map_err(|e| e.to_string())?;
    if authenticator.mode_label() == "dev-mode" && !local_addr.ip().is_loopback() {
        return Err(format!(
            "refusing to listen on {local_addr}: FDAI_OPERATOR_API_DEV_MODE accepts requests without credentials and is allowed only on a loopback address"
        ));
    }
    let static_desc = cfg
        .static_dir
        .as_ref()
        .map_or_else(|| String::from("none"), |p| p.display().to_string());
    let store = RuntimeStateStore::open_from_env();
    let infra = crate::live_infra::LiveInfraHandle::from_env();
    let own_host_guard = matches!(cfg.service_id.as_str(), "hub" | "release-hub");
    if !own_host_guard {
        infra.spawn_kafka_sse_bridge(store.clone());
    }
    println!(
        "AXUM_LISTENING http://{local_addr} service={} auth={} static={static_desc} pg={} kafka={}",
        cfg.service_id,
        authenticator.mode_label(),
        infra.pg_configured(),
        infra.kafka_configured()
    );
    // The hubs keep an audit log of their own and have no Console.
    if !own_host_guard {
        let database = crate::runtime_settings_store::database_from_env()
            .filter(|_| crate::service_log::is_the_service(&cfg.service_id, local_addr));
        crate::service_log::start(&cfg.service_id, database.clone());
        crate::outbound_paths::spawn(&cfg.service_id, database);
    }
    let app = build_axum_router_with_store_infra_and_routes(
        cfg,
        authenticator,
        store,
        infra,
        service_routes,
        route_guard,
    );
    let app = if own_host_guard {
        app
    } else {
        app.layer(axum::middleware::from_fn(crate::service_log::log_requests))
    };
    // The hubs enforce their own trusted-host list; every other loopback-bound service must not
    // answer a browser that reached it through a re-pointed (rebound) DNS name.
    let app = if local_addr.ip().is_loopback() && !own_host_guard {
        app.layer(axum::middleware::from_fn(crate::host_guard::enforce_loopback_host))
    } else {
        app
    };
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .map_err(|e| format!("axum serve error: {e}"))?;
    if !own_host_guard {
        crate::service_log::finish().await;
    }
    Ok(local_addr.port())
}

pub(super) async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
