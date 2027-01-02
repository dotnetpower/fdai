// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Static asset and icon serving with strict path-traversal containment,
//! pre-compressed gzip caching, zero-copy static bytes, and ETag/304 support.

use axum::{
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use flate2::Compression;
use hyper::body::Bytes;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock as StdRwLock};
use std::time::Instant;
use tokio::sync::RwLock;

use crate::perf_http::{
    accepts_gzip_encoding, etag_matches_if_none_match, fnv1a_etag_hex, gzip_compress_bytes,
    is_compressible_content_type, record_gzip_saved, record_static_304, short_content_hash,
    MIN_GZIP_COMPRESS_BYTES,
};
use crate::AppState;

pub const META_STRIP_CSS: &str = include_str!("../templates/components/meta-strip.css");
pub const PARTS_CSS: &str = include_str!("../assets/css/fdai-console-parts.css");
pub const CHAT_ANSWER_CSS: &str = include_str!("../assets/css/fdai-chat-answer.css");
/// Comes last, so the look of shared controls is the same on every screen.
pub const STANDARD_CSS: &str = include_str!("../assets/css/fdai-console-standard.css");
pub const SHARED_CSS: &str = concat!(
    include_str!("../assets/css/fdai-console-shared.css"),
    "\n",
    include_str!("../assets/css/fdai-console-parts.css"),
    "\n",
    include_str!("../assets/css/fdai-chat-answer.css"),
    "\n",
    include_str!("../templates/components/meta-strip.css"),
    "\n",
    include_str!("../assets/css/fdai-console-standard.css"),
);
pub const SHARED_SHELL_JS: &str = concat!(
    include_str!("../assets/js/shell/01-nav-and-chrome.js"),
    include_str!("../assets/js/shell/01b-account-menu.js"),
    include_str!("../assets/js/shell/01c-first-discovery.js"),
    include_str!("../assets/js/shell/01d-outbound-paths.js"),
    include_str!("../assets/js/shell/01e-access-gaps.js"),
    include_str!("../assets/js/shell/01f-inbox.js"),
    include_str!("../assets/js/shell/01g-answer-ready.js"),
    include_str!("../assets/js/shell/02a-chat-side-panes.js"),
    include_str!("../assets/js/shell/02b-agent-mentions.js"),
    include_str!("../assets/js/shell/02c-screen-text.js"),
    include_str!("../assets/js/shell/02d-attached-files.js"),
    include_str!("../assets/js/shell/02-chat-drawer.js"),
    include_str!("../assets/js/shell/03-ontology-graph.js"),
    include_str!("../assets/js/shell/04a-icon-catalog.js"),
    include_str!("../assets/js/shell/04a-product-icons.js"),
    include_str!("../assets/js/shell/04-panels-and-settings.js"),
    include_str!("../assets/js/shell/04b-parts.js"),
    include_str!("../assets/js/shell/04c-canvas.js"),
    include_str!("../assets/js/shell/04d-access-rights.js"),
    include_str!("../assets/js/shell/04e-resource-fresh.js"),
    include_str!("../assets/js/shell/04f-page-refresh.js"),
    include_str!("../assets/js/shell/04g-time.js"),
    include_str!("../assets/js/shell/04h-tab-keys.js"),
    include_str!("../assets/js/shell/04i-toast.js"),
    include_str!("../assets/js/shell/04j-lesson.js"),
    include_str!("../assets/js/shell/05-svg-and-charts.js"),
    include_str!("../assets/js/shell/06-tooltips-and-zoom.js"),
    include_str!("../assets/js/shell/07-jobs-and-highlight.js"),
    include_str!("../assets/js/shell/08-bootstrap-and-utils.js"),
    include_str!("../assets/js/shell/09-extensions.js"),
    include_str!("../assets/js/shell/10-tail.js"),
    include_str!("../assets/js/shell/11-people-picker.js"),
);
pub const LIVE_CLIENT_JS: &str = concat!(
    include_str!("../assets/js/live/01-hydration-and-pulse.js"),
    include_str!("../assets/js/live/02-humanizers-and-ticker.js"),
    include_str!("../assets/js/live/03-licensing-watermark.js"),
);
pub const I18N_CATALOG_JS: &str = concat!(
    include_str!("../assets/js/i18n-catalog/01-overview-operations.js"),
    include_str!("../assets/js/i18n-catalog/02-agents-governance.js"),
    include_str!("../assets/js/i18n-catalog/03-evidence-settings.js"),
    include_str!("../assets/js/i18n-catalog/04-labs-chat-shared.js"),
    include_str!("../assets/js/i18n-catalog/05-screen-text-overview-agents-evidence.js"),
    include_str!("../assets/js/i18n-catalog/06-screen-text-ops-governance-settings.js"),
    include_str!("../assets/js/i18n-catalog/07-screen-text-integrations.js"),
    include_str!("../assets/js/i18n-catalog/08-screen-patterns.js"),
    include_str!("../assets/js/i18n-catalog/09-screen-text-other-states.js"),
    include_str!("../assets/js/i18n-catalog/10-screen-text-settings-states.js"),
    include_str!("../assets/js/i18n-catalog/11-screen-text-labels-and-server-text.js"),
    include_str!("../assets/js/i18n-catalog/12-screen-patterns-states.js"),
    include_str!("../assets/js/i18n-catalog/13-page-text-overview-to-chat.js"),
    include_str!("../assets/js/i18n-catalog/14-page-text-governance.js"),
    include_str!("../assets/js/i18n-catalog/15-page-text-settings-labs.js"),
    include_str!("../assets/js/i18n-catalog/16-page-text-components.js"),
    include_str!("../assets/js/i18n-catalog/17-page-patterns.js"),
    include_str!("../assets/js/i18n-catalog/18-security-finding-sentences.js"),
    include_str!("../assets/js/i18n-catalog/19-page-text-empty-and-error-states.js"),
    include_str!("../assets/js/i18n-catalog/20-page-text-ai-chat.js"),
    include_str!("../assets/js/i18n-catalog/20-page-text-resource-screens.js"),
    include_str!("../assets/js/i18n-catalog/21-resource-screen-patterns.js"),
    include_str!("../assets/js/i18n-catalog/22-concept-names.js"),
    include_str!("../assets/js/i18n-catalog/23-page-text-remaining.js"),
    include_str!("../assets/js/i18n-catalog/24-detail-panels.js"),
    include_str!("../assets/js/i18n-catalog/25-azure-recommendations.js"),
    include_str!("../assets/js/i18n-catalog/26-action-names.js"),
);
pub const I18N_JS: &str = concat!(
    include_str!("../assets/js/i18n/01-exact-dictionary.js"),
    include_str!("../assets/js/i18n/02-engine-and-observer.js"),
);
pub const CHAT_ENGINE_JS: &str = concat!(
    include_str!("../assets/js/chat-engine/01-core-and-markdown.js"),
    include_str!("../assets/js/chat-engine/01b-smooth-stream.js"),
    include_str!("../assets/js/chat-engine/01c-flowchart.js"),
    include_str!("../assets/js/chat-engine/01d-command-check.js"),
    include_str!("../assets/js/chat-engine/02-trajectory-and-telemetry.js"),
    include_str!("../assets/js/chat-engine/03-support-and-insights.js"),
    include_str!("../assets/js/chat-engine/03b-support-case-opening.js"),
    include_str!("../assets/js/chat-engine/03c-missing-rights.js"),
    include_str!("../assets/js/chat-engine/03d-outside-consent.js"),
    include_str!("../assets/js/chat-engine/03e-answer-delivery.js"),
    include_str!("../assets/js/chat-engine/03f-outside-writes.js"),
    include_str!("../assets/js/chat-engine/04-ag-ui-and-stream.js"),
    include_str!("../assets/js/chat-engine/04c-added-words.js"),
    include_str!("../assets/js/chat-engine/05-tail.js"),
);
pub const ADVISOR_INLINE_JS: &str = include_str!("../assets/js/fdai-advisor-inline.js");
pub const SUBSCRIPTION_SHIELD_INLINE_JS: &str =
    include_str!("../assets/js/fdai-subscription-shield-inline.js");
pub const THREAT_MAP_WEBGL_JS: &str = concat!(
    include_str!("../assets/js/threat-map/01-geo-and-shaders.js"),
    include_str!("../assets/js/threat-map/02-engine-and-ui.js"),
);

/// The 2D and the 3D map of the resources screen. The page asks for them when a person opens that view.
pub const RESOURCE_MAP_JS: &str = include_str!("../assets/js/fdai-resource-map.js");
pub const RESOURCE_CITY_JS: &str = include_str!("../assets/js/fdai-resource-city.js");

const MAX_ICON_CACHE_ENTRIES: usize = 256;
const MAX_ICON_CACHE_BYTES: usize = 256 * 1024;

struct PrebuiltAsset {
    raw: Bytes,
    gzip: Option<Bytes>,
    etag: String,
    version: String,
}

impl PrebuiltAsset {
    fn from_static(src: &'static str) -> Self {
        let bytes = src.as_bytes();
        let etag = fnv1a_etag_hex(bytes);
        let version = short_content_hash(bytes);
        let gzip = if bytes.len() >= MIN_GZIP_COMPRESS_BYTES {
            gzip_compress_bytes(bytes, Compression::best())
                .filter(|gz| gz.len() < bytes.len())
                .map(Bytes::from)
        } else {
            None
        };
        Self {
            raw: Bytes::from_static(bytes),
            gzip,
            etag,
            version,
        }
    }

    fn from_owned(src: String) -> Self {
        let bytes = src.into_bytes();
        let etag = fnv1a_etag_hex(&bytes);
        let version = short_content_hash(&bytes);
        let gzip = if bytes.len() >= MIN_GZIP_COMPRESS_BYTES {
            gzip_compress_bytes(&bytes, Compression::best())
                .filter(|gz| gz.len() < bytes.len())
                .map(Bytes::from)
        } else {
            None
        };
        Self {
            raw: Bytes::from(bytes),
            gzip,
            etag,
            version,
        }
    }
}

struct CachedStaticFile {
    raw: Bytes,
    gzip: Option<Bytes>,
    etag: String,
    content_type: &'static str,
    inserted_at: Instant,
}

static SHARED_CSS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static SHARED_SHELL_JS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static CODE_HIGHLIGHT_JS_PREBUILT: OnceLock<Option<PrebuiltAsset>> = OnceLock::new();
static LIVE_CLIENT_JS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static I18N_CATALOG_JS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static I18N_JS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static CHAT_ENGINE_JS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static ADVISOR_INLINE_JS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static SUBSCRIPTION_SHIELD_JS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static THREAT_MAP_WEBGL_JS_PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
static CONTAINED_FILE_CACHE: OnceLock<RwLock<HashMap<PathBuf, CachedStaticFile>>> = OnceLock::new();
static DOMAIN_ASSET_CACHE: OnceLock<RwLock<HashMap<String, Arc<PrebuiltAsset>>>> = OnceLock::new();
static DOMAIN_ASSET_VERSION_CACHE: OnceLock<StdRwLock<HashMap<String, String>>> = OnceLock::new();

fn contained_file_cache() -> &'static RwLock<HashMap<PathBuf, CachedStaticFile>> {
    CONTAINED_FILE_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn prebuilt_shared_css() -> &'static PrebuiltAsset {
    SHARED_CSS_PREBUILT.get_or_init(|| PrebuiltAsset::from_static(SHARED_CSS))
}
fn prebuilt_shared_shell_js() -> &'static PrebuiltAsset {
    SHARED_SHELL_JS_PREBUILT.get_or_init(|| PrebuiltAsset::from_static(SHARED_SHELL_JS))
}
fn prebuilt_live_client_js() -> &'static PrebuiltAsset {
    LIVE_CLIENT_JS_PREBUILT.get_or_init(|| PrebuiltAsset::from_static(LIVE_CLIENT_JS))
}
fn prebuilt_i18n_catalog_js() -> &'static PrebuiltAsset {
    I18N_CATALOG_JS_PREBUILT.get_or_init(|| PrebuiltAsset::from_static(I18N_CATALOG_JS))
}
fn prebuilt_i18n_js() -> &'static PrebuiltAsset {
    I18N_JS_PREBUILT.get_or_init(|| PrebuiltAsset::from_static(I18N_JS))
}
fn prebuilt_chat_engine_js() -> &'static PrebuiltAsset {
    CHAT_ENGINE_JS_PREBUILT.get_or_init(|| PrebuiltAsset::from_static(CHAT_ENGINE_JS))
}
fn prebuilt_advisor_inline_js() -> &'static PrebuiltAsset {
    ADVISOR_INLINE_JS_PREBUILT.get_or_init(|| PrebuiltAsset::from_static(ADVISOR_INLINE_JS))
}
fn prebuilt_subscription_shield_js() -> &'static PrebuiltAsset {
    SUBSCRIPTION_SHIELD_JS_PREBUILT
        .get_or_init(|| PrebuiltAsset::from_static(SUBSCRIPTION_SHIELD_INLINE_JS))
}
fn prebuilt_threat_map_webgl_js() -> &'static PrebuiltAsset {
    THREAT_MAP_WEBGL_JS_PREBUILT.get_or_init(|| PrebuiltAsset::from_static(THREAT_MAP_WEBGL_JS))
}

fn prebuilt_resource_map_js() -> &'static PrebuiltAsset {
    static PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
    PREBUILT.get_or_init(|| PrebuiltAsset::from_static(RESOURCE_MAP_JS))
}
fn prebuilt_resource_city_js() -> &'static PrebuiltAsset {
    static PREBUILT: OnceLock<PrebuiltAsset> = OnceLock::new();
    PREBUILT.get_or_init(|| PrebuiltAsset::from_static(RESOURCE_CITY_JS))
}

fn extract_code_highlight_source(shell: &str) -> Option<String> {
    let start = "  const FDAI_HL_MAX_CHARS";
    let end = "  window.fdaiRenderInlineCodeText = fdaiRenderInlineCodeText;";
    shell.split_once(start).and_then(|(_, rest)| {
        rest.split_once(end)
            .map(|(body, _)| format!("(function(){{\n{start}{body}{end}\n}})();"))
    })
}

fn prebuilt_code_highlight_js() -> Option<&'static PrebuiltAsset> {
    CODE_HIGHLIGHT_JS_PREBUILT
        .get_or_init(|| {
            extract_code_highlight_source(SHARED_SHELL_JS).map(PrebuiltAsset::from_owned)
        })
        .as_ref()
}

/// Returns the deterministic 8-hex content hash token for a built-in static asset,
/// enabling immutable cache-busting query strings (`?v=<hash>`) in rendered HTML.
#[must_use]
pub fn asset_version_token(asset_file: &str) -> &'static str {
    match asset_file {
        "fdai-console-shared.css" => prebuilt_shared_css().version.as_str(),
        "fdai-console-shell.js" => prebuilt_shared_shell_js().version.as_str(),
        "fdai-console-live.js" => prebuilt_live_client_js().version.as_str(),
        "fdai-console-i18n-catalog.js" => prebuilt_i18n_catalog_js().version.as_str(),
        "fdai-console-i18n.js" => prebuilt_i18n_js().version.as_str(),
        "fdai-chat-engine.js" => prebuilt_chat_engine_js().version.as_str(),
        "fdai-advisor-inline.js" => prebuilt_advisor_inline_js().version.as_str(),
        "fdai-subscription-shield-inline.js" => prebuilt_subscription_shield_js().version.as_str(),
        "fdai-threat-map-webgl.js" => prebuilt_threat_map_webgl_js().version.as_str(),
        _ => "v1",
    }
}

fn matches_version_query(uri: &Uri, expected_version: &str) -> bool {
    if expected_version.is_empty() {
        return false;
    }
    uri.query().is_some_and(|q| {
        q.split('&')
            .any(|kv| kv.strip_prefix("v=") == Some(expected_version))
    })
}

fn serve_prebuilt_response(
    headers: &HeaderMap,
    uri: &Uri,
    prebuilt: &PrebuiltAsset,
    content_type: &'static str,
) -> Response {
    let cache_control = if matches_version_query(uri, &prebuilt.version) {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=300, must-revalidate"
    };
    let etag_val = HeaderValue::from_str(&prebuilt.etag)
        .unwrap_or_else(|_| HeaderValue::from_static("\"v1\""));
    if let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if etag_matches_if_none_match(inm, &prebuilt.etag) {
            record_static_304();
            let mut resp = StatusCode::NOT_MODIFIED.into_response();
            let h = resp.headers_mut();
            h.insert(header::ETAG, etag_val);
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(cache_control),
            );
            h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
            return resp;
        }
    }

    let wants_gzip = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(accepts_gzip_encoding);

    if wants_gzip {
        if let Some(gz) = prebuilt.gzip.as_ref() {
            record_gzip_saved(prebuilt.raw.len(), gz.len());
            let mut resp = (StatusCode::OK, gz.clone()).into_response();
            let h = resp.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
            h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(cache_control),
            );
            h.insert(header::ETAG, etag_val);
            h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
            return resp;
        }
    }

    let mut resp = (StatusCode::OK, prebuilt.raw.clone()).into_response();
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    h.insert(header::ETAG, etag_val);
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    resp
}

fn serve_embedded_asset(
    headers: &HeaderMap,
    uri: &Uri,
    rel_path: &str,
    embedded: &'static str,
    prebuilt: &PrebuiltAsset,
    content_type: &'static str,
) -> Response {
    if crate::template_loader::dev_reload_enabled() {
        let body = crate::template_loader::asset_text(rel_path, embedded);
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, "no-store"),
            ],
            body.into_owned(),
        )
            .into_response();
    }
    serve_prebuilt_response(headers, uri, prebuilt, content_type)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/assets/fdai-console-shared.css", get(serve_shared_css))
        .route("/fdai-console-shared.css", get(serve_shared_css))
        .route("/assets/fdai-console-shell.js", get(serve_shared_shell_js))
        .route(
            "/assets/fdai-code-highlight.js",
            get(serve_code_highlight_js),
        )
        .route("/fdai-console-shell.js", get(serve_shared_shell_js))
        .route("/assets/fdai-console-live.js", get(serve_live_client_js))
        .route("/fdai-console-live.js", get(serve_live_client_js))
        .route(
            "/assets/fdai-console-i18n-catalog.js",
            get(serve_i18n_catalog_js),
        )
        .route("/fdai-console-i18n-catalog.js", get(serve_i18n_catalog_js))
        .route("/assets/fdai-console-i18n.js", get(serve_i18n_js))
        .route("/fdai-console-i18n.js", get(serve_i18n_js))
        .route("/assets/fdai-chat-engine.js", get(serve_chat_engine_js))
        .route("/fdai-chat-engine.js", get(serve_chat_engine_js))
        .route(
            "/assets/fdai-advisor-inline.js",
            get(serve_advisor_inline_js),
        )
        .route("/fdai-advisor-inline.js", get(serve_advisor_inline_js))
        .route(
            "/assets/fdai-subscription-shield-inline.js",
            get(serve_subscription_shield_inline_js),
        )
        .route(
            "/fdai-subscription-shield-inline.js",
            get(serve_subscription_shield_inline_js),
        )
        .route(
            "/assets/fdai-threat-map-webgl.js",
            get(serve_threat_map_webgl_js),
        )
        .route("/fdai-threat-map-webgl.js", get(serve_threat_map_webgl_js))
        .route("/assets/fdai-resource-map.js", get(serve_resource_map_js))
        .route("/assets/fdai-resource-city.js", get(serve_resource_city_js))
        .route("/assets/fdai-domain/{*path}", get(serve_domain_asset))
        .route("/brand/{*path}", get(serve_brand_asset))
        .route("/favicon.ico", get(serve_root_icon))
        .route("/apple-touch-icon.png", get(serve_root_icon))
        .route("/azure-icons/{*path}", get(serve_azure_icon))
        .route("/agent-icons/{*path}", get(serve_agent_icon))
        .route("/vendor-icons/{*path}", get(serve_vendor_icon))
}

fn domain_asset_kind(domain_path: &str) -> Option<(&str, &'static str)> {
    let (domain, extension) = domain_path.rsplit_once('.')?;
    let kind = match extension {
        "css" => "text/css; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        _ => return None,
    };
    if matches!(
        domain,
        "overview"
            | "operations"
            | "agents"
            | "governance"
            | "evidence"
            | "settings"
            | "labs"
            | "chat"
            | "components"
            | "components_v2"
    ) {
        Some((domain, kind))
    } else {
        None
    }
}

fn domain_asset_source(domain: &str, content_type: &str) -> Option<String> {
    let html = crate::template_loader::domain_html(domain);
    let extracted = crate::domain_inline_assets::extract_domain_inline_assets(&html);
    let body = if content_type.starts_with("text/css") {
        extracted.css
    } else {
        extracted.js
    };
    (!body.is_empty()).then_some(body)
}

#[must_use]
pub fn domain_asset_version_token(domain: &str, extension: &str) -> String {
    let content_type = if extension == "css" {
        "text/css; charset=utf-8"
    } else {
        "application/javascript; charset=utf-8"
    };
    let cache_key = format!("{domain}.{extension}");
    if !crate::template_loader::dev_reload_enabled() {
        let cache = DOMAIN_ASSET_VERSION_CACHE.get_or_init(|| StdRwLock::new(HashMap::new()));
        if let Ok(guard) = cache.read() {
            if let Some(version) = guard.get(&cache_key) {
                return version.clone();
            }
        }
    }
    let version = domain_asset_source(domain, content_type)
        .map(|body| short_content_hash(body.as_bytes()))
        .unwrap_or_else(|| String::from("v1"));
    if !crate::template_loader::dev_reload_enabled() {
        let cache = DOMAIN_ASSET_VERSION_CACHE.get_or_init(|| StdRwLock::new(HashMap::new()));
        if let Ok(mut guard) = cache.write() {
            guard.insert(cache_key, version.clone());
        }
    }
    version
}

async fn serve_domain_asset(
    headers: HeaderMap,
    uri: Uri,
    AxumPath(path): AxumPath<String>,
) -> Response {
    let Some((domain, content_type)) = domain_asset_kind(&path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if crate::template_loader::dev_reload_enabled() {
        let Some(source) = domain_asset_source(domain, content_type) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, content_type),
                (header::CACHE_CONTROL, "no-store"),
            ],
            source,
        )
            .into_response();
    }
    let cache = DOMAIN_ASSET_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Some(prebuilt) = cache.read().await.get(&path).cloned() {
        return serve_prebuilt_response(&headers, &uri, &prebuilt, content_type);
    }
    let Some(source) = domain_asset_source(domain, content_type) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let prebuilt = Arc::new(PrebuiltAsset::from_owned(source));
    cache.write().await.insert(path, Arc::clone(&prebuilt));
    serve_prebuilt_response(&headers, &uri, &prebuilt, content_type)
}

async fn serve_shared_css(headers: HeaderMap, uri: Uri) -> Response {
    if crate::template_loader::dev_reload_enabled() {
        let base = crate::template_loader::asset_text("css/fdai-console-shared.css", SHARED_CSS);
        let parts = crate::template_loader::asset_text("css/fdai-console-parts.css", PARTS_CSS);
        let answer = crate::template_loader::asset_text("css/fdai-chat-answer.css", CHAT_ANSWER_CSS);
        let extra_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("templates/components/meta-strip.css");
        let extra = std::fs::read_to_string(&extra_path)
            .unwrap_or_else(|_| META_STRIP_CSS.to_string());
        let standard = crate::template_loader::asset_text("css/fdai-console-standard.css", STANDARD_CSS);
        let mut combined = String::with_capacity(base.len() + parts.len() + answer.len() + extra.len() + standard.len() + 4);
        combined.push_str(&base);
        combined.push('\n');
        combined.push_str(&parts);
        combined.push('\n');
        combined.push_str(&answer);
        combined.push('\n');
        combined.push_str(&extra);
        combined.push('\n');
        combined.push_str(&standard);
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/css; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            combined,
        )
            .into_response();
    }
    serve_prebuilt_response(&headers, &uri, prebuilt_shared_css(), "text/css; charset=utf-8")
}

async fn serve_shared_shell_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-console-shell.js",
        SHARED_SHELL_JS,
        prebuilt_shared_shell_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_code_highlight_js(headers: HeaderMap, uri: Uri) -> Response {
    if crate::template_loader::dev_reload_enabled() {
        let shell = crate::template_loader::asset_text("js/fdai-console-shell.js", SHARED_SHELL_JS);
        return match extract_code_highlight_source(&shell) {
            Some(source) => (
                StatusCode::OK,
                [
                    (
                        header::CONTENT_TYPE,
                        "application/javascript; charset=utf-8",
                    ),
                    (header::CACHE_CONTROL, "no-store"),
                ],
                source,
            )
                .into_response(),
            None => {
                eprintln!("code_highlight_asset_unavailable reason=renderer_boundaries_missing");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Shared syntax renderer unavailable",
                )
                    .into_response()
            }
        };
    }
    match prebuilt_code_highlight_js() {
        Some(prebuilt) => serve_prebuilt_response(
            &headers,
            &uri,
            prebuilt,
            "application/javascript; charset=utf-8",
        ),
        None => {
            eprintln!("code_highlight_asset_unavailable reason=renderer_boundaries_missing");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Shared syntax renderer unavailable",
            )
                .into_response()
        }
    }
}

async fn serve_live_client_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-console-live.js",
        LIVE_CLIENT_JS,
        prebuilt_live_client_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_i18n_catalog_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-console-i18n-catalog.js",
        I18N_CATALOG_JS,
        prebuilt_i18n_catalog_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_i18n_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-console-i18n.js",
        I18N_JS,
        prebuilt_i18n_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_chat_engine_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-chat-engine.js",
        CHAT_ENGINE_JS,
        prebuilt_chat_engine_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_advisor_inline_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-advisor-inline.js",
        ADVISOR_INLINE_JS,
        prebuilt_advisor_inline_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_subscription_shield_inline_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-subscription-shield-inline.js",
        SUBSCRIPTION_SHIELD_INLINE_JS,
        prebuilt_subscription_shield_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_threat_map_webgl_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-threat-map-webgl.js",
        THREAT_MAP_WEBGL_JS,
        prebuilt_threat_map_webgl_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_resource_map_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-resource-map.js",
        RESOURCE_MAP_JS,
        prebuilt_resource_map_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_resource_city_js(headers: HeaderMap, uri: Uri) -> Response {
    serve_embedded_asset(
        &headers,
        &uri,
        "js/fdai-resource-city.js",
        RESOURCE_CITY_JS,
        prebuilt_resource_city_js(),
        "application/javascript; charset=utf-8",
    )
}

async fn serve_brand_asset(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rel): AxumPath<String>,
) -> Response {
    serve_contained_file(&state.brand_dir, &rel, &headers).await
}

/// Browsers ask for these two at the root, also when the page names another icon.
async fn serve_root_icon(State(state): State<AppState>, headers: HeaderMap, uri: Uri) -> Response {
    serve_contained_file(&state.brand_dir, uri.path().trim_start_matches('/'), &headers).await
}

async fn serve_azure_icon(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rel): AxumPath<String>,
) -> Response {
    serve_icon("azure-icons", &state.azure_icons_dir, &rel, &headers).await
}

async fn serve_agent_icon(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rel): AxumPath<String>,
) -> Response {
    serve_icon("agent-icons", &state.agent_icons_dir, &rel, &headers).await
}

async fn serve_vendor_icon(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(rel): AxumPath<String>,
) -> Response {
    let dir = state.workspace_root.join("console_rs/assets/vendor-icons");
    serve_icon("vendor-icons", &dir, &rel, &headers).await
}

mod embedded_icons {
    include!(concat!(env!("OUT_DIR"), "/embedded_icons.rs"));
}

/// The icon as it was when this program was built.
pub(crate) fn embedded_icon(route: &str, rel: &str) -> Option<&'static [u8]> {
    let key = format!("{route}/{rel}");
    let icons = embedded_icons::EMBEDDED_ICONS;
    icons.binary_search_by(|(name, _)| (*name).cmp(key.as_str())).ok().map(|at| icons[at].1)
}

/// Icons come from the program itself, because the folder it runs from can be of another version. A
/// file on disk is used for names the program does not carry, and first while templates are reloaded.
async fn serve_icon(route: &str, dir: &Path, rel: &str, headers: &HeaderMap) -> Response {
    let own = embedded_icon(route, rel);
    if own.is_none() || crate::template_loader::dev_reload_enabled() {
        let from_disk = serve_contained_file(dir, rel, headers).await;
        if own.is_none() || from_disk.status() != StatusCode::NOT_FOUND {
            return from_disk;
        }
    }
    let key = PathBuf::from(format!("embedded:{route}")).join(rel);
    if let Some(hit) = contained_file_cache().read().await.get(&key) {
        return build_cached_file_response(hit, headers);
    }
    let entry = cached_static_file(Bytes::from_static(own.unwrap_or_default()), content_type_for_path(&key));
    let response = build_cached_file_response(&entry, headers);
    remember_file(key, entry).await;
    response
}

fn sanitize_relative_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim_start_matches('/');
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let mut clean = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn content_type_for_path(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "css" => "text/css; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn build_cached_file_response(entry: &CachedStaticFile, headers: &HeaderMap) -> Response {
    let etag_val =
        HeaderValue::from_str(&entry.etag).unwrap_or_else(|_| HeaderValue::from_static("\"icon\""));
    if let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if etag_matches_if_none_match(inm, &entry.etag) {
            record_static_304();
            let mut resp = StatusCode::NOT_MODIFIED.into_response();
            let h = resp.headers_mut();
            h.insert(header::ETAG, etag_val);
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            );
            h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
            return resp;
        }
    }

    let wants_gzip = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(accepts_gzip_encoding);
    if wants_gzip {
        if let Some(gz) = entry.gzip.as_ref() {
            let mut resp = (StatusCode::OK, gz.clone()).into_response();
            let h = resp.headers_mut();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(entry.content_type),
            );
            h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            );
            h.insert(header::ETAG, etag_val);
            h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
            return resp;
        }
    }

    let mut resp = (StatusCode::OK, entry.raw.clone()).into_response();
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(entry.content_type),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    h.insert(header::ETAG, etag_val);
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    resp
}

fn cached_static_file(raw: Bytes, content_type: &'static str) -> CachedStaticFile {
    let gzip = if is_compressible_content_type(content_type) && raw.len() >= MIN_GZIP_COMPRESS_BYTES {
        gzip_compress_bytes(&raw, Compression::default())
            .filter(|gz| gz.len() < raw.len())
            .map(Bytes::from)
    } else {
        None
    };
    CachedStaticFile { etag: fnv1a_etag_hex(&raw), raw, gzip, content_type, inserted_at: Instant::now() }
}

/// Keeps a small file in memory. The oldest one leaves when the cache is full.
async fn remember_file(key: PathBuf, entry: CachedStaticFile) {
    if entry.raw.len() > MAX_ICON_CACHE_BYTES {
        return;
    }
    let mut guard = contained_file_cache().write().await;
    if guard.len() >= MAX_ICON_CACHE_ENTRIES && !guard.contains_key(&key) {
        if let Some(oldest_key) =
            guard.iter().min_by_key(|(_, e)| e.inserted_at).map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_key);
        }
    }
    guard.insert(key, entry);
}

async fn serve_contained_file(base_dir: &Path, rel: &str, headers: &HeaderMap) -> Response {
    let Some(clean_rel) = sanitize_relative_path(rel) else {
        return (StatusCode::FORBIDDEN, "Forbidden").into_response();
    };
    let candidate = base_dir.join(clean_rel);
    let dev_reload = crate::template_loader::dev_reload_enabled();
    if !dev_reload {
        let guard = contained_file_cache().read().await;
        if let Some(hit) = guard.get(&candidate) {
            return build_cached_file_response(hit, headers);
        }
    }
    let Ok(base_canon) = tokio::fs::canonicalize(base_dir).await else {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    };
    let Ok(file_canon) = tokio::fs::canonicalize(&candidate).await else {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    };
    if !file_canon.starts_with(&base_canon) {
        return (StatusCode::FORBIDDEN, "Forbidden").into_response();
    }
    match tokio::fs::read(&file_canon).await {
        Ok(bytes) => {
            let entry = cached_static_file(Bytes::from(bytes), content_type_for_path(&file_canon));
            let resp = build_cached_file_response(&entry, headers);
            if !dev_reload {
                remember_file(candidate, entry).await;
            }
            resp
        }
        Err(_) => (StatusCode::NOT_FOUND, "Not Found").into_response(),
    }
}

#[cfg(test)]
mod icon_tests {
    use super::*;

    #[tokio::test]
    async fn icons_come_from_the_program_when_the_folder_lacks_them() {
        let empty = std::env::temp_dir().join("fdai-no-such-icon-folder");
        for (route, name) in [
            ("azure-icons", "log-analytics-workspaces.svg"),
            ("azure-icons", "resource-graph.svg"),
            ("vendor-icons", "kind-firewall.svg"),
            ("agent-icons", "thor.svg"),
        ] {
            let found = serve_icon(route, &empty, name, &HeaderMap::new()).await;
            assert_eq!(found.status(), StatusCode::OK, "{route}/{name}");
            assert_eq!(found.headers()[header::CONTENT_TYPE], "image/svg+xml");
        }
        for name in ["no-such.svg", "README.md"] {
            let missing = serve_icon("azure-icons", &empty, name, &HeaderMap::new()).await;
            assert_eq!(missing.status(), StatusCode::NOT_FOUND, "{name}");
        }
        let outside = serve_icon("azure-icons", &empty, "../Cargo.toml", &HeaderMap::new()).await;
        assert_eq!(outside.status(), StatusCode::FORBIDDEN);
    }
}
