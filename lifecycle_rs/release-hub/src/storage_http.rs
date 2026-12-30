// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use crate::hub_state::CatalogError;
use fdai_http_runtime::http_body_util::{BodyExt, Full, Limited};
use fdai_http_runtime::hyper::body::Bytes;
use fdai_http_runtime::hyper::{header, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::TokioExecutor;
use serde::de::DeserializeOwned;
use std::time::Duration;

pub(super) struct StorageHttp {
    client: Client<
        fdai_http_runtime::hyper_rustls::HttpsConnector<
            fdai_http_runtime::hyper_util::client::legacy::connect::HttpConnector,
        >,
        Full<Bytes>,
    >,
}

impl StorageHttp {
    pub(super) fn new() -> Self {
        let https = HttpsConnectorBuilder::new()
            .with_webpki_roots()
            .https_only()
            .enable_http1()
            .build();
        Self {
            client: Client::builder(TokioExecutor::new()).build(https),
        }
    }

    pub(super) async fn get<T: DeserializeOwned>(
        &self,
        url: &str,
        bearer: Option<&str>,
        storage: bool,
    ) -> Result<(T, Option<String>), CatalogError> {
        let mut request = Request::builder().method(Method::GET).uri(url);
        if let Some(bearer) = bearer {
            request = request.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
        }
        if storage {
            request = request.header("x-ms-version", "2023-11-03");
        }
        let request = request
            .body(Full::new(Bytes::new()))
            .map_err(|_| CatalogError::unavailable("Invalid installation storage request."))?;
        tokio::time::timeout(Duration::from_secs(10), async {
            let response =
                self.client.request(request).await.map_err(|_| {
                    CatalogError::unavailable("Installation storage is unreachable.")
                })?;
            let status = response.status();
            if !status.is_success() {
                return Err(CatalogError::new(
                    if matches!(status.as_u16(), 401 | 403) {
                        status.as_u16()
                    } else {
                        503
                    },
                    match status.as_u16() {
                        401 => "Sign in to read the production installation storage.",
                        403 => {
                            "The current identity cannot read the production installation storage."
                        }
                        404 => {
                            "The production installation storage or its read API is not available."
                        }
                        _ => "The production installation storage read failed.",
                    },
                ));
            }
            let etag = response
                .headers()
                .get(header::ETAG)
                .and_then(|v| v.to_str().ok())
                .map(String::from);
            let bytes = Limited::new(response.into_body(), 16 * 1024 * 1024)
                .collect()
                .await
                .map_err(|_| {
                    CatalogError::unavailable(
                        "Installation storage response is incomplete or too large.",
                    )
                })?
                .to_bytes();
            let body = serde_json::from_slice(&bytes)
                .map_err(|_| CatalogError::unavailable("Invalid installation storage response."))?;
            Ok((body, etag))
        })
        .await
        .map_err(|_| CatalogError::unavailable("Installation storage read timed out."))?
    }
}
