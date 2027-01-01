// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The chat inside Microsoft Teams: which pages Teams may frame, the start page, and the app file.
//!
//! Everything here is off until an administrator turns it on. The start page opens before the
//! sign-in, so it is one file without data.

use crate::AppState;
use axum::{
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use serde_json::{json, Value};
use std::sync::LazyLock;

const SETTING: &str = "FDAI_CONSOLE_TEAMS_TAB";
const START_PAGE: &str = "/teams";
const KOREAN_FILE: &str = "ko.json";

/// The addresses that Microsoft documents for a tab in Teams, and no other Microsoft 365 app.
pub(crate) const TEAMS_HOSTS: &str = " https://teams.microsoft.com https://*.teams.microsoft.com https://*.cloud.microsoft";

const COLOR_ICON: &[u8] = include_bytes!("../templates/teams/color.png");
const OUTLINE_ICON: &[u8] = include_bytes!("../templates/teams/outline.png");

static PAGE: LazyLock<String> = LazyLock::new(|| {
    include_str!("../templates/teams/tab.html")
        .replace("/*FDAI_TEAMS_STYLE*/", include_str!("../templates/teams/tab.css"))
        .replace("/*FDAI_TEAMS_SCRIPT*/", include_str!("../templates/teams/tab.js"))
        .replace(
            "/*FDAI_TEAMS_LIBRARY*/",
            include_str!("../assets/vendor/microsoft-teams-js/MicrosoftTeams.min.js"),
        )
});

fn is_on() -> bool {
    fdai_contracts::runtime_settings::is_on(SETTING)
}

const fn may_be_framed(path: &str, on: bool) -> bool {
    on && matches!(path.as_bytes(), b"/teams" | b"/chat")
}

/// Whether Teams may show this page in its own window.
pub(crate) fn opens_in_teams(path: &str) -> bool {
    may_be_framed(path, is_on())
}

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(START_PAGE, get(start_page))
        .route("/api/v1/settings/teams-app", get(app_file))
}

async fn start_page() -> Response {
    if !is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    ([(header::CACHE_CONTROL, "no-store")], Html(PAGE.as_str())).into_response()
}

/// The host of the Console as people reach it. Teams opens https addresses only.
fn console_host(public_url: Option<&str>, headers: &HeaderMap) -> Option<String> {
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let configured = public_url
        .and_then(|url| url.trim().strip_prefix("https://"))
        .map(|rest| rest.split('/').next().unwrap_or(""));
    let host = configured
        .filter(|host| !host.is_empty())
        .or_else(|| text("x-forwarded-host").and_then(|hosts| hosts.split(',').next()))
        .or_else(|| text("host"))?
        .trim()
        .to_ascii_lowercase();
    let name = host.split(':').next().unwrap_or("");
    let valid = name.contains('.')
        && name.bytes().any(|b| b.is_ascii_alphabetic())
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'));
    valid.then_some(host)
}

/// Always the same for one address, so that a new upload updates the app instead of adding another.
fn app_id(host: &str) -> String {
    let hash = digest(&SHA256, format!("fdai-teams-app:{host}").as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&hash.as_ref()[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

fn manifest(host: &str) -> Value {
    let home = format!("https://{host}");
    json!({
        "$schema": "https://developer.microsoft.com/json-schemas/teams/v1.19/MicrosoftTeams.schema.json",
        "manifestVersion": "1.19",
        // Teams takes a changed file for the same app only with a higher version.
        "version": "1.1.0",
        "id": app_id(host),
        "developer": { "name": "FDAI", "websiteUrl": home, "privacyUrl": home, "termsOfUseUrl": home },
        "name": { "short": "FDAI", "full": "FDAI operations chat" },
        "description": {
            "short": "Ask about your cloud operations and get answers.",
            "full": "Opens the chat of the FDAI Console inside Teams. Sign in with your Microsoft work account."
        },
        "localizationInfo": {
            "defaultLanguageTag": "en",
            "additionalLanguages": [{ "languageTag": "ko", "file": KOREAN_FILE }]
        },
        "icons": { "color": "color.png", "outline": "outline.png" },
        "accentColor": "#2B7FE0",
        "staticTabs": [{
            "entityId": "fdai-chat",
            "name": "Chat",
            "contentUrl": format!("{home}{START_PAGE}"),
            "websiteUrl": format!("{home}/chat"),
            "scopes": ["personal"]
        }],
        "validDomains": [host]
    })
}

/// The words of the app for people who use Teams in Korean.
fn korean_words() -> Value {
    json!({
        "$schema": "https://developer.microsoft.com/json-schemas/teams/v1.19/MicrosoftTeams.Localization.schema.json",
        "name.short": "FDAI",
        "name.full": "FDAI 운영 채팅",
        "description.short": "클라우드 운영 상태를 묻고 답을 받습니다.",
        "description.full": "FDAI 콘솔의 채팅을 Teams 안에서 엽니다. 회사 Microsoft 계정으로 로그인합니다.",
        "staticTabs[0].name": "채팅"
    })
}

async fn app_file(headers: HeaderMap) -> Response {
    let public_url = fdai_contracts::runtime_settings::var("FDAI_CONSOLE_PUBLIC_URL").ok();
    let Some(host) = console_host(public_url.as_deref(), &headers) else {
        return (
            StatusCode::CONFLICT,
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": { "code": "https_address_needed" } })),
        )
            .into_response();
    };
    let text = manifest(&host).to_string();
    let korean = korean_words().to_string();
    let files = [
        ("manifest.json", text.as_bytes()),
        (KOREAN_FILE, korean.as_bytes()),
        ("color.png", COLOR_ICON),
        ("outline.png", OUTLINE_ICON),
    ];
    (
        [
            (header::CONTENT_TYPE, "application/zip"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"fdai-teams-app.zip\""),
            (header::CACHE_CONTROL, "no-store"),
        ],
        stored_zip(&files),
    )
        .into_response()
}

/// A ZIP file without compression. It holds a few small files, so 32-bit sizes are enough.
#[allow(clippy::cast_possible_truncation)]
fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut index) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        // Version 2.0, UTF-8 names, stored, 1 January 1980, then the checksum and sizes.
        let mut entry = Vec::from([20, 0, 0, 8, 0, 0, 0, 0, 33, 0]);
        for number in [crc.sum(), data.len() as u32, data.len() as u32] {
            entry.extend(number.to_le_bytes());
        }
        entry.extend((name.len() as u16).to_le_bytes());
        entry.extend([0, 0]);
        index.extend(b"PK\x01\x02\x14\x00");
        index.extend(&entry);
        index.extend([0; 10]);
        index.extend((out.len() as u32).to_le_bytes());
        index.extend(name.as_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&entry);
        out.extend(name.as_bytes());
        out.extend(*data);
    }
    let start = out.len() as u32;
    out.extend(&index);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([(files.len() as u16).to_le_bytes(), (files.len() as u16).to_le_bytes()].concat());
    out.extend((index.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_may_frame_two_pages_and_only_when_it_is_on() {
        assert!(may_be_framed("/teams", true) && may_be_framed("/chat", true));
        for path in ["/", "/chat/", "/overview/dashboard", "/settings/runtime", "/setup/logs", "/api/v1/chat"] {
            assert!(!may_be_framed(path, true), "{path}");
        }
        assert!(!may_be_framed("/teams", false) && !may_be_framed("/chat", false));
        assert!(TEAMS_HOSTS.split_whitespace().all(|host| host.starts_with("https://")));
    }

    #[test]
    fn the_start_page_needs_no_other_file() {
        assert!(!PAGE.contains("/*FDAI_TEAMS_") && !PAGE.contains("<link") && !PAGE.contains(" src="));
        assert_eq!(PAGE.matches("</script").count(), 2, "the library must not close its own script");
    }

    #[test]
    fn the_app_file_opens_the_chat_of_this_console() {
        let mut headers = HeaderMap::new();
        for local in ["127.0.0.1:5290", "localhost:5290", "console.example.com/x"] {
            headers.insert("host", local.parse().unwrap());
            assert_eq!(console_host(None, &headers), None, "{local}");
        }
        assert_eq!(console_host(Some("https://Console.example.com/"), &headers).as_deref(), Some("console.example.com"));
        headers.insert("host", "console.example.com".parse().unwrap());
        assert_eq!(console_host(Some("http://127.0.0.1:5290"), &headers).as_deref(), Some("console.example.com"));

        let app = manifest("console.example.com");
        assert_eq!(app["staticTabs"][0]["contentUrl"], "https://console.example.com/teams");
        assert_eq!(app["localizationInfo"]["additionalLanguages"][0]["file"], KOREAN_FILE);
        assert_eq!(korean_words()["staticTabs[0].name"], "채팅");
        assert_eq!(app["validDomains"], json!(["console.example.com"]));
        assert_eq!(app["id"], manifest("console.example.com")["id"]);
        assert_ne!(app["id"], manifest("other.example.com")["id"]);
        assert!(crate::account_profile::is_uuid(app["id"].as_str().unwrap()));
    }
}
