// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use fdai_adapter_cloud::cross_tenant_auth::FederatedSignInError;
use fdai_adapter_cloud::KeylessAzureAdapter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const M365_TENANT: &str = "11111111-2222-3333-4444-555555555555";
const APP_ID: &str = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

/// Answers each connection with the next `(status line, body)` and returns the raw requests.
async fn serve(
    answers: Vec<(&'static str, &'static str)>,
) -> Result<(String, tokio::task::JoinHandle<Vec<String>>), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let handle = tokio::spawn(async move {
        let mut seen = Vec::new();
        for (status, body) in answers {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let mut raw = Vec::new();
            let mut buf = [0_u8; 4096];
            loop {
                let n = stream.read(&mut buf).await.unwrap_or(0);
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw);
                let done = text.split_once("\r\n\r\n").is_some_and(|(head, rest)| {
                    let expected = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|v| v.parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    rest.len() >= expected
                });
                if n == 0 || done {
                    break;
                }
            }
            seen.push(String::from_utf8_lossy(&raw).to_string());
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
        seen
    });
    Ok((format!("http://127.0.0.1:{port}"), handle))
}

#[tokio::test]
async fn signs_in_to_the_other_tenant_with_the_assertion() -> Result<(), String> {
    let (base, server) = serve(vec![(
        "200 OK",
        r#"{"access_token":"graph-token","expires_in":3599}"#,
    )])
    .await?;
    let adapter = KeylessAzureAdapter::try_new(None)?;
    let token = adapter
        .acquire_federated_app_token(
            M365_TENANT,
            APP_ID,
            "mi-token",
            "https://graph.microsoft.com",
            Some(&base),
        )
        .await
        .map_err(|e| format!("{e:?}"))?;
    assert_eq!(token, "graph-token");
    let seen = server.await.map_err(|e| e.to_string())?;
    assert!(seen[0].starts_with(&format!("POST /{M365_TENANT}/oauth2/v2.0/token")));
    for field in [
        format!("client_id={APP_ID}"),
        String::from("scope=https%3A%2F%2Fgraph.microsoft.com%2F.default"),
        String::from("client_assertion=mi-token"),
    ] {
        assert!(seen[0].contains(&field), "missing {field}");
    }
    assert!(!seen[0].contains("client_secret"));
    Ok(())
}

#[tokio::test]
async fn keeps_only_the_error_code_of_a_rejection() -> Result<(), String> {
    let (base, server) = serve(vec![(
        "401 Unauthorized",
        r#"{"error":"invalid_client","error_description":"AADSTS700213: No matching federated identity record","error_codes":[700213]}"#,
    )])
    .await?;
    let adapter = KeylessAzureAdapter::try_new(None)?;
    let err = adapter
        .acquire_federated_app_token(
            M365_TENANT,
            APP_ID,
            "mi-token",
            "https://graph.microsoft.com",
            Some(&base),
        )
        .await;
    assert_eq!(
        err,
        Err(FederatedSignInError::Rejected {
            http_status: 401,
            aadsts: Some(700_213)
        })
    );
    let _ = server.await;
    Ok(())
}

#[tokio::test]
async fn refuses_identifiers_that_could_change_the_request_url() -> Result<(), String> {
    let adapter = KeylessAzureAdapter::try_new(None)?;
    for (tenant, app, field) in [
        ("common", APP_ID, "tenant_id"),
        ("../../evil", APP_ID, "tenant_id"),
        (M365_TENANT, "app", "client_id"),
    ] {
        let got = adapter
            .acquire_federated_app_token(
                tenant,
                app,
                "mi-token",
                "https://graph.microsoft.com",
                None,
            )
            .await;
        assert_eq!(got, Err(FederatedSignInError::InvalidInput(field)));
    }
    Ok(())
}
