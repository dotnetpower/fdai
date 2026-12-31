// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::axum::{extract::Path, http::StatusCode, response::IntoResponse as _, routing::get, Router};

/// The public signature of `fdai-core-control-plane` in release 0.6.94.
const BUNDLE: &[u8] = include_bytes!("test_bundle.json");
const MANIFEST: &[u8] = include_bytes!("test_signature_manifest.json");
const IMAGE: &str = "sha256:a8f9072c15ce3bb152df0a9ebd3a090b68a15141989276c404f4047143e1f414";
const OTHER_IMAGE: &str = "sha256:5a8971f51d24b297d3635560cccf19f19a41ebcad22411323601f7491dade559";
const SIGNATURE: &str = "sha256:387a72a45ad35546d092308119815b389fe3b1eb6ad69319864df5327a465bcf";

fn reason(result: Result<(), SignatureError>) -> String {
    result.err().map(|error| error.to_string()).unwrap_or_else(|| String::from("accepted"))
}

/// The bundle with one text replaced by another.
fn changed(pointer: &str, change: impl Fn(&str) -> String) -> Vec<u8> {
    let mut bundle: Value = serde_json::from_slice(BUNDLE).unwrap_or_default();
    let new = bundle.pointer(pointer).and_then(Value::as_str).map(change);
    if let (Some(slot), Some(new)) = (bundle.pointer_mut(pointer), new) {
        *slot = Value::String(new);
    }
    serde_json::to_vec(&bundle).unwrap_or_default()
}

fn changed_content(pointer: &str, from: &str, to: &str) -> Vec<u8> {
    changed(pointer, |old| {
        let content = String::from_utf8(STANDARD.decode(old).unwrap_or_default()).unwrap_or_default();
        assert!(content.contains(from));
        STANDARD.encode(content.replace(from, to))
    })
}

#[test]
fn the_published_signature_is_accepted_only_for_its_image_and_its_workflow() {
    assert_eq!(verify_bundle(BUNDLE, IMAGE, RELEASE_SIGNER), Ok(()));
    assert!(reason(verify_bundle(BUNDLE, OTHER_IMAGE, RELEASE_SIGNER)).contains("another image"));
    let fork = RELEASE_SIGNER.replace("dotnetpower", "someone");
    assert!(reason(verify_bundle(BUNDLE, IMAGE, &fork)).contains("not by"));
    let branch = RELEASE_SIGNER.replace("heads/main", "heads/other");
    assert!(reason(verify_bundle(BUNDLE, IMAGE, &branch)).contains("not by"));
}

#[test]
fn a_changed_signature_is_refused() {
    const ENTRY: &str = "/verificationMaterial/tlogEntries/0";
    let at = |field: &str| format!("{ENTRY}/{field}");
    // Another image in the signed content: the log entry no longer matches it.
    let content = changed_content("/dsseEnvelope/payload", &IMAGE[7..], &OTHER_IMAGE[7..]);
    assert!(reason(verify_bundle(&content, OTHER_IMAGE, RELEASE_SIGNER)).contains("another signature"));
    // The same with a log entry to match: the log did not sign that entry.
    let body = changed_content(&at("canonicalizedBody"), "\"dsse\"", "\"dssf\"");
    assert!(reason(verify_bundle(&body, IMAGE, RELEASE_SIGNER)).contains("log did not sign"));
    // A time at which the certificate had expired.
    let time = changed(&at("integratedTime"), |_| String::from("1898418532"));
    assert!(reason(verify_bundle(&time, IMAGE, RELEASE_SIGNER)).contains("log did not sign"));
    let log = changed(&at("logId/keyId"), |_| STANDARD.encode([7; 32]));
    assert!(reason(verify_bundle(&log, IMAGE, RELEASE_SIGNER)).contains("a log that FDAI doesn't know"));
    let signed = changed("/dsseEnvelope/signatures/0/sig", |_| STANDARD.encode([7; 70]));
    assert!(reason(verify_bundle(&signed, IMAGE, RELEASE_SIGNER)).contains("another signature"));
    let kind = changed("/dsseEnvelope/payloadType", |_| String::from("text/plain"));
    assert!(reason(verify_bundle(&kind, IMAGE, RELEASE_SIGNER)).contains("unknown type"));
    let certificate = changed("/verificationMaterial/certificate/rawBytes", |old| {
        let mut der = STANDARD.decode(old).unwrap_or_default();
        if let Some(last) = der.last_mut() {
            *last ^= 1;
        }
        STANDARD.encode(der)
    });
    assert!(reason(verify_bundle(&certificate, IMAGE, RELEASE_SIGNER)).contains("another signature"));
    assert!(reason(verify_bundle(b"{}", IMAGE, RELEASE_SIGNER)).contains("exactly one entry"));
}

#[test]
fn a_certificate_from_another_issuer_is_refused() {
    let bundle: Value = serde_json::from_slice(BUNDLE).unwrap_or_default();
    let certificate = decoded(&bundle, "/verificationMaterial/certificate/rawBytes").unwrap_or_default();
    assert!(issued_through(&certificate, GITHUB_ISSUER));
    assert!(!issued_through(&certificate, "https://accounts.example.com"));
    // Another trusted authority would not be accepted: the pinned root is not a generic web root.
    assert!(!TRUST.contains("PRIVATE"));
}

#[test]
fn releases_from_the_first_signed_one_need_a_signature() {
    for release in ["0.6.94", "v0.6.94", "0.6.100", "0.7.0", "1.0.0", "0.6.94-rc.1", "", "latest"] {
        assert!(release_must_be_signed(release), "{release}");
    }
    for release in ["0.6.93", "0.6.37", "v0.5.200", "0.6.93-rc.9"] {
        assert!(!release_must_be_signed(release), "{release}");
    }
}

async fn registry(signed: bool, storage_answers: bool) -> Result<String, String> {
    let listener = crate::tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let host = listener.local_addr().map_err(|e| e.to_string())?.to_string();
    let blob = if storage_answers { String::from("/storage") } else { String::from("http://127.0.0.1:1/storage") };
    let blob = if storage_answers { format!("http://{host}{blob}") } else { blob };
    let app = Router::new()
        .route("/oauth2/token", get(|| async { r#"{"access_token":"t"}"# }))
        .route("/v2/fdai-core-control-plane/referrers/{digest}", get(move |Path(digest): Path<String>| async move {
            if signed && (digest == IMAGE || digest == OTHER_IMAGE) {
                format!(r#"{{"manifests":[{{"artifactType":"application/spdx+json","digest":"{OTHER_IMAGE}"}},{{"artifactType":"{BUNDLE_TYPE}.v0.3+json","digest":"{SIGNATURE}"}}]}}"#)
            } else {
                String::from(r#"{"manifests":[]}"#)
            }
        }))
        // What a proxy that blocks the registry answers.
        .route("/v2/not-in-the-registry/referrers/{digest}", get(|| async { "<html>Blocked</html>" }))
        .route("/v2/fdai-core-control-plane/manifests/{digest}", get(|| async { MANIFEST }))
        .route("/v2/fdai-core-control-plane/blobs/{digest}", get(move || async move {
            (StatusCode::TEMPORARY_REDIRECT, [("location", blob)]).into_response()
        }))
        .route("/storage", get(|| async { BUNDLE }));
    crate::tokio::spawn(async move { crate::axum::serve(listener, app).await });
    Ok(host)
}

#[tokio::test]
async fn the_signature_is_read_from_the_registry() -> Result<(), String> {
    let image = |digest: &str| [(String::from("fdai-core-control-plane"), String::from(digest))];
    let host = registry(true, true).await?;
    let found = verify_images(&host, &image(IMAGE), RELEASE_SIGNER).await;
    assert_eq!(found, Ok(BTreeMap::from([(String::from(IMAGE), String::from(SIGNATURE))])));
    // A signature that somebody attached to another image doesn't count.
    let moved = verify_images(&host, &image(OTHER_IMAGE), RELEASE_SIGNER).await;
    assert!(matches!(moved, Err((_, SignatureError::Invalid(_)))), "{moved:?}");
    let bad_name = verify_images(&host, &[(String::from("a b"), String::from(IMAGE))], RELEASE_SIGNER).await;
    assert!(matches!(bad_name, Err((_, SignatureError::Invalid(_)))), "{bad_name:?}");

    let host = registry(false, true).await?;
    let missing = verify_images(&host, &image(IMAGE), RELEASE_SIGNER).await;
    assert!(matches!(missing, Err((_, SignatureError::Missing))), "{missing:?}");

    // A firewall that opens the registry but not its storage host: the message names the closed one.
    let host = registry(true, false).await?;
    let closed = verify_images(&host, &image(IMAGE), RELEASE_SIGNER).await;
    assert!(matches!(&closed, Err((_, SignatureError::Unreachable(host, reason))) if host == "127.0.0.1:1" && !reason.is_empty()), "{closed:?}");
    Ok(())
}

#[tokio::test]
async fn a_blocked_registry_is_read_through_the_release_hub() -> Result<(), String> {
    let image = |digest: &str| [(String::from("fdai-core-control-plane"), String::from(digest))];
    let source = registry(true, true).await?;
    // The Hub hands over what the registry has, and a broken Hub hands over something else.
    let hub = |changed: bool| {
        let source = source.clone();
        async move {
            let listener = crate::tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
            let address = format!("http://{}", listener.local_addr().map_err(|e| e.to_string())?);
            let path = format!("{RELAY_PATH}{{repository}}/{{digest}}");
            let app = Router::new().route(&path, get(move |Path((repository, digest)): Path<(String, String)>| async move {
                let mut answer = relay_signatures(&source, &repository, &digest).await.unwrap_or_default();
                if changed {
                    answer["signatures"][0]["bundle"] = Value::from(STANDARD.encode(b"{}"));
                }
                answer.to_string()
            }));
            crate::tokio::spawn(async move { crate::axum::serve(listener, app).await });
            Ok::<_, String>(address)
        }
    };
    let good = hub(false).await?;
    let found = verify_images_with("127.0.0.1:1", Some(&good), &image(IMAGE), RELEASE_SIGNER).await;
    assert_eq!(found, Ok(BTreeMap::from([(String::from(IMAGE), String::from(SIGNATURE))])));
    // The Hub is only a messenger: the signature must still belong to the image and to the signer.
    for (digest, signer) in [(OTHER_IMAGE, RELEASE_SIGNER), (IMAGE, "https://example.com/other")] {
        let refused = verify_images_with("127.0.0.1:1", Some(&good), &image(digest), signer).await;
        assert!(matches!(refused, Err((_, SignatureError::Invalid(_)))), "{refused:?}");
    }
    let bad = hub(true).await?;
    let refused = verify_images_with("127.0.0.1:1", Some(&bad), &image(IMAGE), RELEASE_SIGNER).await;
    assert!(matches!(refused, Err((_, SignatureError::Invalid(_)))), "{refused:?}");
    // Without a Hub, and with one that doesn't answer, the message names the registry.
    for hub in [None, Some("http://127.0.0.1:2")] {
        let closed = verify_images_with("127.0.0.1:1", hub, &image(IMAGE), RELEASE_SIGNER).await;
        assert!(matches!(&closed, Err((_, SignatureError::Unreachable(host, _))) if host == "127.0.0.1:1"), "{closed:?}");
    }
    // An image that the registry says is unsigned is refused through the Hub as well.
    let unsigned = [(String::from("fdai-unsigned"), String::from(IMAGE))];
    let refused = verify_images_with("127.0.0.1:1", Some(&good), &unsigned, RELEASE_SIGNER).await;
    assert!(matches!(refused, Err((_, SignatureError::Missing))), "{refused:?}");
    // A caller may go on when a signature could not be read, so a refused image is reported first.
    let images = ["not-in-the-registry", "fdai-core-control-plane"].map(|name| (String::from(name), String::from(OTHER_IMAGE)));
    let unread = verify_images_with(&source, None, &images[..1], RELEASE_SIGNER).await;
    assert!(matches!(unread, Err((_, SignatureError::Unreachable(..)))), "{unread:?}");
    let both = verify_images_with(&source, None, &images, RELEASE_SIGNER).await;
    assert!(matches!(both, Err((_, SignatureError::Invalid(_)))), "{both:?}");
    Ok(())
}

#[tokio::test]
async fn curl_reads_what_the_built_in_client_reads() -> Result<(), String> {
    let host = registry(true, true).await?;
    let source = Registry::new(&host);
    source.through_curl.store(true, Ordering::Relaxed);
    let found = source.check("fdai-core-control-plane", IMAGE, RELEASE_SIGNER).await;
    assert_eq!(found, Ok(String::from(SIGNATURE)));
    let refused = get_with_curl("http://127.0.0.1:1/", "*/*", Some("t")).await;
    assert!(matches!(&refused, Some(Err(reason)) if reason.starts_with("curl: (")), "{:?}", refused.map(|r| r.map(|a| a.status)));
    Ok(())
}

#[tokio::test]
async fn only_releases_with_signed_images_are_checked() -> Result<(), String> {
    let digest = format!("sha256:{}", "a".repeat(64));
    // No registry answers at port 1, so an accepted result proves that nothing was read.
    let image = [format!("fdai-console-v1@{digest}")];
    let old = check_release_images("0.6.93", "127.0.0.1:1", &image).await?;
    assert_eq!(old, serde_json::json!({"status": "not-signed", "signatures": {}}));
    let unnamed = check_release_images("0.6.94", "127.0.0.1:1", &[digest]).await;
    assert!(unnamed.is_err_and(|error| error.contains("repository@sha256")));
    let wrong = check_release_images("0.6.94", "127.0.0.1:1", &[String::from("fdai-console-v1@latest")]).await;
    assert!(wrong.is_err_and(|error| error.contains("was refused")));
    Ok(())
}

/// `fdai-core-control-plane` of release 0.7.24 as the public registry has it.
const RELEASE: &str = include_str!("test_release.json");

fn release(field: &str) -> String {
    let release: Value = serde_json::from_str(RELEASE).unwrap_or_default();
    release.get(field).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// A registry with this release. It asks for a sign-in, and `from` in the image settings reads `to`.
async fn own_registry(from: &'static str, to: &'static str) -> Result<String, String> {
    let listener = crate::tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let host = listener.local_addr().map_err(|e| e.to_string())?.to_string();
    let answer = move |headers: crate::axum::http::HeaderMap, Path((kind, name)): Path<(String, String)>| async move {
        if headers.get("authorization").is_none_or(|value| value != "Bearer t") {
            return (StatusCode::UNAUTHORIZED, String::new());
        }
        let signature = release("signature");
        let body = match (kind.as_str(), name.as_str()) {
            ("referrers", name) if name == release("digest") => {
                format!(r#"{{"manifests":[{{"artifactType":"{BUNDLE_TYPE}.v0.3+json","digest":"{signature}"}}]}}"#)
            }
            ("referrers", _) => String::from(r#"{"manifests":[]}"#),
            ("manifests", name) if name == signature => release("signature_manifest"),
            ("manifests", name) if name == release("digest") || name.starts_with("0.7.") => release("manifest"),
            ("manifests", _) => return (StatusCode::NOT_FOUND, String::new()),
            (_, name) if release("manifest").contains(name) => release("settings").replace(from, to),
            _ => release("bundle"),
        };
        (StatusCode::OK, body)
    };
    let app = Router::new().route("/v2/core/{kind}/{name}", get(answer));
    crate::tokio::spawn(async move { crate::axum::serve(listener, app).await });
    Ok(host)
}

#[tokio::test]
async fn the_version_of_an_image_comes_from_what_was_signed() -> Result<(), String> {
    let host = own_registry("", "").await?;
    let digest = release("digest");
    let read = |image: &'static str, signer: &'static str| {
        let (host, digest) = (host.clone(), digest.clone());
        async move { signed_version((&host, "core", if image.is_empty() { &digest } else { image }), "t", signer).await }
    };
    assert_eq!(read("", RELEASE_SIGNER).await, Ok(Some([0, 7, 24])));
    assert_eq!(read("0.7.24", RELEASE_SIGNER).await, Ok(Some([0, 7, 24])));
    assert_eq!(read("0.7.25", RELEASE_SIGNER).await, Ok(None), "a tag that was moved to another release");
    assert_eq!(read("latest", RELEASE_SIGNER).await, Err(SignatureError::Missing));
    assert!(matches!(read(OTHER_IMAGE, RELEASE_SIGNER).await, Err(SignatureError::Missing)));
    assert!(matches!(read("", "https://github.com/someone/fdai").await, Err(SignatureError::Invalid(_))));
    assert!(matches!(read("a/../b", RELEASE_SIGNER).await, Err(SignatureError::Invalid(_))));
    let closed = signed_version((&host, "core", &digest), "other", RELEASE_SIGNER).await;
    assert!(matches!(closed, Err(SignatureError::Unreachable(..))), "{closed:?}");
    // The statement was changed after the signature.
    let host = own_registry("0.7.24", "0.7.99").await?;
    let changed = signed_version((&host, "core", &digest), "t", RELEASE_SIGNER).await;
    assert!(matches!(changed, Err(SignatureError::Invalid(_))), "{changed:?}");
    Ok(())
}

#[test]
fn only_a_release_number_is_a_version() {
    assert_eq!(release_version("0.7.24"), Some([0, 7, 24]));
    assert!(release_version("0.7.9") < release_version("0.7.10"));
    for text in ["", "latest", "0.0.0", "0.0.0-ci", "0.7", "0.7.24.1", "0.7.24-rc.1", "v0.7.24", "0.7.+4", "0..4", "0.7.9999999999"] {
        assert_eq!(release_version(text), None, "{text}");
    }
}
