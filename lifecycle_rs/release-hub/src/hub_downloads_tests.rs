// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    use super::*;
    use crate::hub_routes::build_release_hub_router_with_state;
    use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
    use fdai_http_runtime::hyper::body::Bytes;
    use fdai_http_runtime::hyper::Request as HyperRequest;
    use fdai_http_runtime::hyper_util::client::legacy::Client;
    use fdai_http_runtime::hyper_util::rt::TokioExecutor;

    // The installer has no token, so a hub that asks for sign-in must still serve the pinned address.
    #[tokio::test]
    async fn pinned_program_address_needs_no_sign_in() {
        use fdai_http_runtime::axum::http::{HeaderMap, Method};
        let auth = fdai_http_runtime::OperatorAuthenticator::new(fdai_http_runtime::AuthMode::StaticTestBearer {
            expected_token: String::from("synthetic-token"),
        });
        let policy = fdai_http_runtime::HubRemotePolicy {
            service_id: String::from("release-hub"),
            remote_origin: Some(String::from("https://hub.example.com")),
            tenant_id: Some(String::from("00000000-0000-0000-0000-000000000000")),
            public_catalog_export: true,
            ..Default::default()
        };
        let allowed = |path: String| {
            let (auth, policy) = (&auth, &policy);
            async move { fdai_http_runtime::enforce_hub_remote_auth(auth, policy, &HeaderMap::new(), &Method::GET, &path, true).await.is_ok() }
        };
        assert!(allowed(format!("/v1/downloads/fdai-hub/linux-x86_64.sha256-{}", "a".repeat(64))).await);
        assert!(!allowed(String::from("/v1/installations")).await);
    }

    #[test]
    fn sanitize_base_url_blocks_shell_injection_and_falls_back() {
        assert_eq!(
            sanitize_public_base_url("https://hub.msfdai.com/"),
            "https://hub.msfdai.com"
        );
        assert_eq!(
            sanitize_public_base_url("http://127.0.0.1:8022"),
            "http://127.0.0.1:8022"
        );
        assert_eq!(
            sanitize_public_base_url("https://hub.msfdai.com; rm -rf /"),
            DEFAULT_PUBLIC_RELEASE_HUB_URL
        );
        assert_eq!(
            sanitize_public_base_url("https://hub.msfdai.com$(whoami)"),
            DEFAULT_PUBLIC_RELEASE_HUB_URL
        );
        assert_eq!(
            sanitize_public_base_url("ftp://evil.example.com"),
            DEFAULT_PUBLIC_RELEASE_HUB_URL
        );
    }

    #[test]
    fn resolve_public_base_url_rejects_untrusted_host_header_injection() {
        let st = ReleaseHubState::open_ephemeral();
        let mut evil_headers = HeaderMap::new();
        evil_headers.insert(header::HOST, "evil.attacker.example".parse().unwrap());
        assert_eq!(
            resolve_public_base_url(&evil_headers, &st),
            DEFAULT_PUBLIC_RELEASE_HUB_URL
        );
        let mut local_headers = HeaderMap::new();
        local_headers.insert(header::HOST, "127.0.0.1:18022".parse().unwrap());
        assert_eq!(
            resolve_public_base_url(&local_headers, &st),
            "http://127.0.0.1:18022"
        );
    }

    #[test]
    fn validate_download_slugs_rejects_traversal_and_unknown_inputs() {
        assert_eq!(
            validate_download_slugs("fdai-hub", "linux-x86_64"),
            Ok(("fdai-hub", "linux-x86_64"))
        );
        assert_eq!(
            validate_download_slugs("fdai-console-v1", "darwin-aarch64"),
            Ok(("fdai-console-v1", "darwin-aarch64"))
        );
        assert!(validate_download_slugs("../etc/passwd", "linux-x86_64").is_err());
        assert!(validate_download_slugs("fdai-hub", "../../etc/shadow").is_err());
        assert!(validate_download_slugs("unknown-bin", "linux-x86_64").is_err());
        assert!(validate_download_slugs("fdai-hub", "solaris-sparc").is_err());
        assert_eq!(
            validate_download_slugs("fdai-log", "windows-x86_64"),
            Ok(("fdai-log", "windows-x86_64"))
        );
        assert_eq!(
            validate_download_slugs("fdai-log", "linux-x86_64"),
            Ok(("fdai-log", "linux-x86_64"))
        );
        assert_eq!(
            validate_download_slugs("fdai-log-win", "windows-x86_64"),
            Ok(("fdai-log-win", "windows-x86_64"))
        );
        assert_eq!(
            validate_download_slugs("fdai-log-win", "windows-x86_64-zip"),
            Ok(("fdai-log-win", "windows-x86_64-zip"))
        );
    }

    #[test]
    fn install_script_enforces_tls_exact_checksum_tuple_and_atomic_mv() {
        let script = render_posix_install_script("https://hub.msfdai.com", "1.2.3", "RELEASE");
        assert!(script.contains("set -eu"));
        assert!(script.contains("umask 077"));
        assert!(script.contains("command -v curl"));
        assert!(script.contains("--proto '=https' --tlsv1.2"));
        assert!(script.contains("Non-loopback --hub-url must use https://"));
        assert!(script.contains("/v1/downloads/checksums.txt"));
        assert!(script.contains("/v1/downloads/manifest.sig"));
        assert!(script.contains("STAGED_TMP=\"${INSTALL_DIR}/.${tool}.tmp.$$\""));
        assert!(script.contains("fdai-console-v1 --host 127.0.0.1 --port 5290"));
        assert!(script.contains("fdai-hub start --release-hub https://hub.msfdai.com"));
        assert!(script.contains("fdai-log"));
        let ps1 = render_powershell_install_script("https://hub.msfdai.com", "0.9.0", "RELEASE");
        assert!(ps1.contains("[string]$Tool = \"fdaictl\""));
        assert!(ps1.contains("Non-loopback -HubUrl must use https://"));
        assert!(ps1.contains("X-FDAI-SHA256"));
        assert!(ps1.contains("Get-FileHash -Path $TmpFile -Algorithm SHA256"));
        assert!(ps1.contains("/v1/downloads/checksums.txt"));
        assert!(ps1.contains("SetEnvironmentVariable(\"Path\", $NewUserPath, \"User\")"));
        assert!(ps1.contains("fdai-log"));
        assert!(ps1.contains("windows-x86_64"));
    }

    #[tokio::test]
    async fn release_hub_router_serves_signed_manifest_checksums_sig_and_blocks_bad_slugs() {
        let state = ReleaseHubState::open_ephemeral();
        let app = build_release_hub_router_with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();

        let resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/install"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let install_body =
            String::from_utf8(resp.into_body().collect().await.unwrap().to_bytes().to_vec())
                .unwrap();
        assert!(install_body.contains("checksums.txt"));

        let resp2 = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/manifest"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp2.status(), StatusCode::OK);
        let etag = resp2
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .unwrap()
            .to_string();
        let manifest_json: Value =
            serde_json::from_slice(&resp2.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(manifest_json["topology"], "single-global-release-hub");
        assert!(!manifest_json["signature_ed25519"].as_str().unwrap_or("").is_empty());
        assert_eq!(manifest_json["one_line_install"]["curl"]["ga_published"], true);
        assert_eq!(manifest_json["one_line_install"]["curl_cli"]["ga_published"], true);
        assert_eq!(manifest_json["one_line_install"]["powershell_cli"]["ga_published"], true);
        assert_eq!(manifest_json["one_line_install"]["npm"]["ga_published"], false);

        // ETag 304 check
        let resp304 = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/manifest"))
                    .header("if-none-match", etag)
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp304.status(), StatusCode::NOT_MODIFIED);

        // manifest.sig & checksums.txt endpoints return 200
        let sig_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/manifest.sig"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sig_resp.status(), StatusCode::OK);
        let sig_txt =
            String::from_utf8(sig_resp.into_body().collect().await.unwrap().to_bytes().to_vec())
                .unwrap();
        assert!(sig_txt.contains("sig_b64:"));
        assert!(sig_txt.contains("canonical_b64:"));

        let chk_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/checksums.txt"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(chk_resp.status(), StatusCode::OK);

        let bad_slug = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/evil-bin/linux-x86_64"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_slug.status(), StatusCode::BAD_REQUEST);

        srv.abort();
    }

    #[tokio::test]
    async fn an_address_with_a_checksum_returns_that_program_or_nothing() {
        let tmp = std::env::temp_dir().join(format!("fdai-rh-pinned-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let program = b"ELF-new-program";
        fs::write(tmp.join("fdai-hub-linux-x86_64"), program).unwrap();
        let headers = HeaderMap::new();
        let get = |target: String| {
            let (tmp, headers) = (tmp.clone(), headers.clone());
            async move {
                let resp =
                    serve_download_from_dir(Some(tmp.as_path()), "fdai-hub", &target, Method::GET, &headers).await;
                let cache = resp.headers()["cache-control"].to_str().unwrap().to_string();
                let status = resp.status();
                let body = fdai_http_runtime::axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
                (status, cache, body)
            }
        };
        let digest = sha256_hex(program);

        let (status, cache, body) = get(format!("linux-x86_64.sha256-{digest}")).await;
        assert_eq!((status, body.as_ref()), (StatusCode::OK, program.as_slice()));
        assert!(cache.contains("immutable"), "{cache}");

        // The program without a checksum changes with a new version, so no cache may keep it.
        let (status, cache, _) = get("linux-x86_64".into()).await;
        assert_eq!((status, cache.as_str()), (StatusCode::OK, "no-cache"));

        // The checksum of an earlier version gets no other program, and no cache keeps that answer.
        let (status, cache, _) = get(format!("linux-x86_64.sha256-{}", "0".repeat(64))).await;
        assert_eq!((status, cache.as_str()), (StatusCode::NOT_FOUND, "no-store"));
        let (status, _, _) = get("linux-x86_64.sha256-abc".into()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Runs the real install script while the site changes to a new version: the first list is the old one.
    #[tokio::test]
    async fn the_install_script_reads_the_list_again_when_a_new_version_goes_live() {
        use fdai_http_runtime::axum::{extract::Path as P, http::header::HeaderName, routing::get, Router};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        if !matches!(os, "linux") {
            return;
        }
        let program = "#!/bin/sh\necho new\n";
        let digest = sha256_hex(program.as_bytes());
        let reads = Arc::new(AtomicUsize::new(0));
        let (list_reads, new) = (reads.clone(), digest.clone());
        let wanted = format!("{os}-{arch}.sha256-{digest}");
        let app = Router::new()
            .route(
                "/v1/downloads/checksums.txt",
                get(move || async move {
                    let sha = if list_reads.fetch_add(1, Ordering::SeqCst) == 0 { "0".repeat(64) } else { new };
                    format!("{sha}  fdai-hub-{os}-{arch}\n")
                }),
            )
            .route(
                "/v1/downloads/fdai-hub/{target}",
                get(move |P(target): P<String>| async move {
                    if target == wanted {
                        Ok(([(HeaderName::from_static("x-fdai-sha256"), digest)], program))
                    } else {
                        Err(StatusCode::NOT_FOUND)
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let dir = std::env::temp_dir().join(format!("fdai-rh-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("install.sh"), render_posix_install_script(&base, "1.2.3", "RELEASE")).unwrap();
        let out = tokio::process::Command::new("sh")
            .arg(dir.join("install.sh"))
            .args(["--tool", "fdai-hub", "--dir"])
            .arg(dir.join("bin"))
            .env("FDAI_INSTALL_RETRY_SECS", "0")
            .env("NO_PROXY", "127.0.0.1")
            .output()
            .await
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(fs::read_to_string(dir.join("bin/fdai-hub")).unwrap(), program);
        assert_eq!(reads.load(Ordering::SeqCst), 2);

        // Without --tool it installs what the list offers. Only a program asked for by name must be there.
        let run = |args: &'static [&'static str], bin: &'static str| {
            let mut c = tokio::process::Command::new("sh");
            c.arg(dir.join("install.sh")).args(args).arg("--dir").arg(dir.join(bin));
            c.env("FDAI_INSTALL_RETRY_SECS", "0").env("NO_PROXY", "127.0.0.1");
            c
        };
        let out = run(&[], "all").output().await.unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(fs::read_to_string(dir.join("all/fdai-hub")).unwrap(), program);
        assert!(text.contains("left out: fdai-console-v1 fdaictl fdai-log"), "{text}");
        assert!(text.contains("fdai-hub start") && !text.contains("fdai-console-v1 --host"), "{text}");
        let out = run(&["--tool", "fdai-console-v1"], "one").output().await.unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("not yet published"));
        srv.abort();
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn release_hub_serves_fdai_log_win_exe_and_zip_artifacts() {
        let tmp = std::env::temp_dir().join(format!(
            "fdai-rh-dl-test-{}-{}",
            std::process::id(),
            now_unix_secs()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let zip_v1_bytes = b"PK\x03\x04-encrypted-zip-test-payload-v0.1.1";
        let zip_v2_bytes = b"PK\x03\x04-encrypted-zip-test-payload-v0.1.2";
        let log_bytes = b"ELF-fdai-log-test-payload";
        let ctl_bytes = b"ELF-fdaictl-test-payload";
        fs::write(tmp.join("fdai-log-win.version"), "0.1.2\n").unwrap();
        fs::write(tmp.join("fdai-log-win-0.1.1-windows-x86_64.zip"), zip_v1_bytes).unwrap();
        fs::write(tmp.join("fdai-log-win-0.1.2-windows-x86_64.zip"), zip_v2_bytes).unwrap();
        fs::write(tmp.join("fdai-log.version"), "0.1.0\n").unwrap();
        fs::write(tmp.join("fdai-log-linux-x86_64"), log_bytes).unwrap();
        fs::write(tmp.join("fdaictl-linux-x86_64"), ctl_bytes).unwrap();
        fs::write(tmp.join("fdai-hub-linux-x86_64"), ctl_bytes).unwrap();

        let headers = HeaderMap::new();
        // Legacy target slug resolves to the latest version (0.1.2)
        for zip_slug in ["windows-x86_64-zip", "fdai-log-win-0.1.2-windows-x86_64.zip"] {
            let zip_resp = serve_download_from_dir(
                Some(tmp.as_path()),
                "fdai-log-win",
                zip_slug,
                Method::GET,
                &headers,
            )
            .await;
            assert_eq!(zip_resp.status(), StatusCode::OK);
            assert_eq!(
                zip_resp
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok()),
                Some("application/zip")
            );
            assert_eq!(
                zip_resp
                    .headers()
                    .get("content-disposition")
                    .and_then(|v| v.to_str().ok()),
                Some("attachment; filename=\"fdai-log-win-0.1.2-windows-x86_64.zip\"")
            );
            let zip_body = fdai_http_runtime::axum::body::to_bytes(zip_resp.into_body(), 1024)
                .await
                .unwrap();
            assert_eq!(zip_body.as_ref(), zip_v2_bytes);
        }

        // Previous retained version (0.1.1) remains independently downloadable
        let prev_resp = serve_download_from_dir(
            Some(tmp.as_path()),
            "fdai-log-win",
            "fdai-log-win-0.1.1-windows-x86_64.zip",
            Method::GET,
            &headers,
        )
        .await;
        assert_eq!(prev_resp.status(), StatusCode::OK);
        assert_eq!(
            prev_resp
                .headers()
                .get("content-disposition")
                .and_then(|v| v.to_str().ok()),
            Some("attachment; filename=\"fdai-log-win-0.1.1-windows-x86_64.zip\"")
        );
        let prev_body = fdai_http_runtime::axum::body::to_bytes(prev_resp.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(prev_body.as_ref(), zip_v1_bytes);

        // Non-existent explicit version returns 404 (never silently falls back to latest)
        let missing_ver = serve_download_from_dir(
            Some(tmp.as_path()),
            "fdai-log-win",
            "fdai-log-win-0.9.9-windows-x86_64.zip",
            Method::GET,
            &headers,
        )
        .await;
        assert_eq!(missing_ver.status(), StatusCode::NOT_FOUND);

        // Unversioned legacy file for fdai-log still resolves under its versioned URL
        let log_resp = serve_download_from_dir(
            Some(tmp.as_path()),
            "fdai-log",
            "fdai-log-0.1.0-linux-x86_64",
            Method::GET,
            &headers,
        )
        .await;
        assert_eq!(log_resp.status(), StatusCode::OK);

        let published = collect_published_binaries_from(Some(tmp.as_path())).await;
        assert!(published.iter().any(|r| {
            r.tool == "fdai-log-win"
                && r.target == "windows-x86_64-zip"
                && r.version.as_deref() == Some("0.1.1")
                && r.sha256.is_some()
                && r.mtime_secs.is_some()
        }));
        assert!(published.iter().any(|r| {
            r.tool == "fdai-log-win"
                && r.target == "windows-x86_64-zip"
                && r.version.as_deref() == Some("0.1.2")
                && r.sha256.is_some()
        }));
        assert!(!published.iter().any(|r| {
            r.tool == "fdai-log" && r.target == "windows-x86_64-zip"
        }));

        // Latest-only view for signed manifest/checksums selects only 0.1.2
        let latest = collect_latest_binaries_from(Some(tmp.as_path())).await;
        let win_latest: Vec<&PublishedBinary> = latest
            .iter()
            .filter(|r| r.tool == "fdai-log-win" && r.sha256.is_some())
            .collect();
        assert_eq!(win_latest.len(), 1);
        assert_eq!(win_latest[0].version.as_deref(), Some("0.1.2"));

        // Direct downloads for non-indexed installer tools still work
        let ctl_resp = serve_download_from_dir(
            Some(tmp.as_path()),
            "fdaictl",
            "linux-x86_64",
            Method::GET,
            &headers,
        )
        .await;
        assert_eq!(ctl_resp.status(), StatusCode::OK);

        let root_html_resp = render_root_index_response(
            "https://hub.msfdai.com",
            "0.1.1",
            "RELEASE",
            &published,
            &headers,
            false,
        );
        assert_eq!(root_html_resp.status(), StatusCode::OK);
        let root_html = String::from_utf8(
            fdai_http_runtime::axum::body::to_bytes(root_html_resp.into_body(), 65536)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(root_html.contains("<h1>Index of /v1/downloads</h1>"));
        assert!(root_html.contains("Last modified"));
        assert!(root_html.contains("<pre>"));
        assert!(root_html.contains("<a href=\"/v1/downloads/fdai-log/\">fdai-log/</a>"));
        assert!(root_html.contains("<a href=\"/v1/downloads/fdai-log-win/\">fdai-log-win/</a>"));
        assert!(!root_html.contains("fdai-hub/"));
        assert!(!root_html.contains("fdaictl/"));
        assert!(!root_html.contains("fdai-console-v1/"));
        assert!(!root_html.contains("checksums.txt"));
        assert!(!root_html.contains("/v1/downloads/manifest"));
        assert!(!root_html.contains("manifest.sig"));
        assert!(!root_html.contains("class=\"card\""));

        let mut json_headers = HeaderMap::new();
        json_headers.insert(header::ACCEPT, header::HeaderValue::from_static("application/json"));
        let root_json_resp = render_root_index_response(
            "https://hub.msfdai.com",
            "0.1.1",
            "RELEASE",
            &published,
            &json_headers,
            false,
        );
        assert_eq!(root_json_resp.status(), StatusCode::OK);
        let root_json: Value = serde_json::from_slice(
            &fdai_http_runtime::axum::body::to_bytes(root_json_resp.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(root_json["schema_version"], "fdai.release-downloads-index.v1");
        assert_eq!(root_json["published_file_count"], 3);
        let dir_tools: Vec<&str> = root_json["directories"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d["tool"].as_str())
            .collect();
        assert_eq!(dir_tools, vec!["fdai-log", "fdai-log-win"]);
        assert_eq!(root_json["files"].as_array().unwrap().len(), 0);

        let tool_html_resp = render_tool_index_response(
            "https://hub.msfdai.com",
            "0.1.1",
            "RELEASE",
            "fdai-log-win",
            &published,
            &headers,
            false,
        );
        assert_eq!(tool_html_resp.status(), StatusCode::OK);
        let tool_html = String::from_utf8(
            fdai_http_runtime::axum::body::to_bytes(tool_html_resp.into_body(), 65536)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(tool_html.contains("<h1>Index of /v1/downloads/fdai-log-win</h1>"));
        assert!(tool_html.contains("<a href=\"/v1/downloads/\">Parent Directory</a>"));
        let pos_v2 = tool_html
            .find("<a href=\"/v1/downloads/fdai-log-win/fdai-log-win-0.1.2-windows-x86_64.zip\">fdai-log-win-0.1.2-windows-x86_64.zip</a>")
            .expect("v0.1.2 zip must be listed");
        let pos_v1 = tool_html
            .find("<a href=\"/v1/downloads/fdai-log-win/fdai-log-win-0.1.1-windows-x86_64.zip\">fdai-log-win-0.1.1-windows-x86_64.zip</a>")
            .expect("v0.1.1 zip must remain listed");
        assert!(pos_v2 < pos_v1, "newest version must sort before older versions");
        assert!(!tool_html.contains("Code signing policy"));
        assert!(!tool_html.contains("SignPath"));
        assert!(!root_html.contains("Code signing policy"));

        assert!(validate_tool_slug("fdai-log").is_ok());
        assert!(validate_tool_slug("fdai-log-win").is_ok());
        assert_eq!(
            validate_tool_slug("fdaictl").err().map(|(s, _)| s),
            Some(StatusCode::NOT_FOUND)
        );
        assert_eq!(
            validate_tool_slug("fdai-hub").err().map(|(s, _)| s),
            Some(StatusCode::NOT_FOUND)
        );
        assert_eq!(
            validate_tool_slug("unknown-tool").err().map(|(s, _)| s),
            Some(StatusCode::NOT_FOUND)
        );
        assert_eq!(
            validate_tool_slug("INVALID_TOOL").err().map(|(s, _)| s),
            Some(StatusCode::BAD_REQUEST)
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn release_hub_router_serves_downloads_directory_listing_and_css() {
        let state = ReleaseHubState::open_ephemeral();
        let app = build_release_hub_router_with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();

        for path in [
            "/v1/downloads",
            "/v1/downloads/",
            "/v1/downloads/fdai-log",
            "/v1/downloads/fdai-log/",
            "/v1/downloads/fdai-log-win",
            "/v1/downloads/fdai-log-win/",
        ] {
            let resp = client
                .request(
                    HyperRequest::builder()
                        .method("GET")
                        .uri(format!("http://127.0.0.1:{port}{path}"))
                        .body(Full::new(Bytes::new()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "expected 200 for {path}");
            let ct = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert!(ct.starts_with("text/html"), "expected text/html for {path}, got {ct}");
        }

        for hidden_dir in ["/v1/downloads/fdaictl/", "/v1/downloads/fdai-hub/", "/v1/downloads/not-a-tool/"] {
            let hidden_resp = client
                .request(
                    HyperRequest::builder()
                        .method("GET")
                        .uri(format!("http://127.0.0.1:{port}{hidden_dir}"))
                        .body(Full::new(Bytes::new()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                hidden_resp.status(),
                StatusCode::NOT_FOUND,
                "expected 404 for {hidden_dir}"
            );
        }

        let css_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/index.css"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(css_resp.status(), StatusCode::OK);
        assert!(css_resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .starts_with("text/css"));

        // Verify static /v1/downloads/manifest still resolves ahead of /{tool}
        let manifest_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/manifest"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(manifest_resp.status(), StatusCode::OK);
        assert_eq!(
            manifest_resp.headers().get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/json")
        );

        let missing_resp = client
            .request(
                HyperRequest::builder()
                    .method("GET")
                    .uri(format!("http://127.0.0.1:{port}/v1/downloads/not-a-tool/"))
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);

        server.abort();
    }
