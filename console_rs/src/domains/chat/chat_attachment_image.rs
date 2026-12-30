// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An attached image. The model writes down what it shows, and that text is the content of the file from
//! then on. Only with the setting on, because text and names in an image can't be masked before.

use super::chat_attachment_document::AttachedDocument;
use super::planned_evidence::post_to_operator;
use super::{extract_safe_auth_headers, redact_sensitive_text};
use crate::AppState;
use axum::http::HeaderMap;
use base64::Engine as _;
use serde_json::json;
use std::time::Duration;

const SETTING: &str = "FDAI_CHAT_IMAGES_TO_MODEL";
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// The page shows these three in the language of the person (`05-tail.js`).
const IMAGES_OFF: &str = "Images are switched off. An administrator can turn on \"Send attached images to the AI model\" in the environment settings.";
const IMAGE_TOO_LARGE: &str = "An image can have up to 8 MB.";
const IMAGE_NOT_READ: &str = "The image could not be read. Attach it again in a moment.";
const DEADLINE: Duration = Duration::from_secs(75);

/// The kind of an image that the model can read, from its first bytes.
pub(super) fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        _ if bytes.starts_with(b"\x89PNG\r\n") => Some("png"),
        _ if bytes.starts_with(b"\xff\xd8\xff") => Some("jpeg"),
        _ if bytes.starts_with(b"GIF8") => Some("gif"),
        _ if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => Some("webp"),
        _ => None,
    }
}

pub(super) async fn read_image(state: &AppState, headers: &HeaderMap, kind: &str, bytes: &[u8]) -> Result<AttachedDocument, String> {
    if !fdai_contracts::runtime_settings::is_on(SETTING) {
        return Err(String::from(IMAGES_OFF));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(String::from(IMAGE_TOO_LARGE));
    }
    let ask = json!({ "type": kind, "data": base64::engine::general_purpose::STANDARD.encode(bytes) });
    let reply = post_to_operator(&state.upstream, &extract_safe_auth_headers(headers), "/chat/image-reading", &ask, DEADLINE).await;
    let text = reply.filter(|reply| reply["available"] == true).and_then(|reply| reply["text"].as_str().map(redact_sensitive_text));
    let Some(text) = text else {
        return Err(String::from(IMAGE_NOT_READ));
    };
    let text = format!("A model wrote down what the image shows. Small text can be misread, so say that a value comes from the image.\n{text}");
    Ok(AttachedDocument { unit: String::from("section"), parts: vec![(1, text)], total_parts: 1, ..AttachedDocument::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_known_by_its_first_bytes() {
        assert_eq!(image_kind(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(image_kind(b"RIFF1234WEBPVP8 "), Some("webp"));
        assert!(image_kind(b"RIFF1234WAVE").is_none() && image_kind(b"<svg/>").is_none() && image_kind(b"").is_none());
    }
}
