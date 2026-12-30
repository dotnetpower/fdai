// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One image that goes to the model with the question of a single call.

use serde_json::{json, Value};

tokio::task_local! {
    static IMAGE: String;
}

/// Runs one model call whose user message also holds `image`, a `data:image/...;base64,` address.
pub async fn with_image<F: std::future::Future>(image: String, call: F) -> F::Output {
    IMAGE.scope(image, call).await
}

/// The user message, with the image of this call when there is one.
pub(crate) fn user_content(text: &str) -> Value {
    IMAGE
        .try_with(|image| json!([{"type": "text", "text": text}, {"type": "image_url", "image_url": {"url": image, "detail": "high"}}]))
        .unwrap_or_else(|_| json!(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_call_with_an_image_sends_one() {
        assert_eq!(user_content("a"), json!("a"));
        let sent = with_image(String::from("data:image/png;base64,QQ=="), async { user_content("a") }).await;
        assert_eq!(sent[1]["image_url"]["url"], "data:image/png;base64,QQ==");
        assert_eq!(user_content("a"), json!("a"));
    }
}
