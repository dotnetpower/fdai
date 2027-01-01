// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One request to Azure Resource Manager, repeated when Azure is busy.

use super::*;

pub(super) async fn send_arm_json(
    method: Method,
    url: &str,
    bearer_token: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    send_arm_json_later(method, url, bearer_token, body).await.map(|(answer, _)| answer)
}

/// The same, with the address where the answer will be when Azure only accepted the request.
pub(super) async fn send_arm_json_later(
    method: Method,
    url: &str,
    bearer_token: &str,
    body: Option<Value>,
) -> Result<(Value, Option<String>), String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);

    let payload = match body {
        Some(v) => Bytes::from(serde_json::to_vec(&v).map_err(|e| e.to_string())?),
        None => Bytes::new(),
    };

    for attempt in 0..crate::azure_log_observer_telemetry::MAX_AZURE_HTTP_ATTEMPTS {
        let mut req = Request::builder()
            .method(method.clone())
            .uri(url)
            .header("Authorization", format!("Bearer {bearer_token}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json");
        if crate::azure_log_observer_telemetry::is_cost_query(url) {
            let (name, client) = crate::azure_log_observer_telemetry::COST_CLIENT;
            req = req.header(name, client);
        }
        if method == Method::POST && payload.is_empty() {
            // Azure refuses an action without a length.
            req = req.header("Content-Length", "0");
        }
        let req = req
            .body(Full::new(payload.clone()))
            .map_err(|e| format!("failed to build ARM request: {e}"))?;

        crate::activity_log_pace::take_turn(url).await;
        let resp = tokio::time::timeout(ARM_REQUEST_TIMEOUT, client.request(req))
            .await
            .map_err(|_| String::from("ARM request timed out"))?
            .map_err(|e| format!("ARM request failed: {e}"))?;

        let status = resp.status();
        let retry_after = crate::azure_log_observer_telemetry::retry_after_of(resp.headers());
        let later = resp.headers().get("location").filter(|_| status.as_u16() == 202).and_then(|v| v.to_str().ok()).map(String::from);
        let quota_reset = resp
            .headers()
            .get("x-ms-user-quota-resets-after")
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let collected = tokio::time::timeout(
            ARM_REQUEST_TIMEOUT,
            Limited::new(resp.into_body(), MAX_ARM_RESPONSE_BYTES).collect(),
        )
        .await
        .map_err(|_| String::from("ARM response body timed out"))?
        .map_err(|e| format!("ARM response read error: {e}"))?;
        let bytes = collected.to_bytes();

        if status.is_success() {
            if later.is_some() {
                return Ok((Value::Null, later));
            }
            return serde_json::from_slice(&bytes)
                .map(|answer| (answer, None))
                .map_err(|e| format!("ARM JSON decode error: {e}"));
        }
        let code = status.as_u16();
        if code == 429 {
            crate::activity_log_pace::was_refused(url);
        }
        if crate::azure_log_observer_telemetry::is_retryable_azure_status(code)
            && attempt + 1 < crate::azure_log_observer_telemetry::MAX_AZURE_HTTP_ATTEMPTS
        {
            let wait_secs = crate::azure_log_observer_telemetry::parse_retry_after_secs(
                retry_after.as_deref(),
                quota_reset.as_deref(),
                attempt,
            );
            tokio::time::sleep(Duration::from_secs(wait_secs)).await;
            continue;
        }
        crate::denied_reads::note(code, url, &bytes, bearer_token);
        let preview = String::from_utf8_lossy(&bytes);
        // Resource Graph says what is wrong with a query only behind a long text.
        let snippet: String = preview.chars().take(if code == 400 { 4_000 } else { 240 }).collect();
        return Err(format!("ARM HTTP {status}: {snippet}"));
    }

    Err(String::from("ARM request exhausted retry attempts"))
}
