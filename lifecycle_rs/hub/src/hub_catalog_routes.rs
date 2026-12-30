// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Hardened catalog, Release Hub, offline bundle, local channel, and config/native routes for Lifecycle Hub.

use crate::hub_catalog::{
    adopt_export_into_state, apply_catalog_trust_approval, build_catalog_trust_json,
    build_update_status_payload, compute_catalog_diff, export_releases_have_valid_digests,
    fetch_http_get_bounded, fetch_release_hub_catalog_preview,
    normalize_release_hub_endpoint, parse_export_releases, provision_from_release_catalog,
    resolve_catalog_import_bytes,
};
use crate::hub_routes::{check_mutation_origin, err_resp, json_resp, read_json_limited};
use crate::hub_security_helpers::{resolve_request_actor, verify_offline_bundle_payload};
use crate::hub_state::{
    canonical_json_bytes, is_valid_installation_id, now_unix_secs, parse_rfc3339_to_unix,
    sha256_hex, BundleImportRecord, HubError, LifecycleHubState, MAX_APPROVAL_BYTES,
    MAX_CATALOG_BYTES, MAX_ENROLLMENT_BYTES, MAX_STATE_BYTES,
};
use fdai_http_runtime::axum::extract::{Path as AxPath, Request, State};
use fdai_http_runtime::axum::http::{HeaderMap, StatusCode};
use fdai_http_runtime::axum::response::Response;
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::VerifiedHubPrincipal;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

const MAX_AUX_MAP_ENTRIES: usize = 1024;

fn is_valid_op_name(op: &str) -> bool {
    !op.is_empty()
        && op.len() <= 64
        && op
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(crate) async fn handle_get_bundle_imports(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let last = guard.bundle_imports.last();
    json_resp(
        StatusCode::OK,
        &json!({
            "last_bundle_id": last.map(|b| b.bundle_id.as_str()),
            "last_imported_at": last.map(|b| b.imported_at.as_str()),
            "metadata_expiry_days": last.map(|b| b.metadata_expiry_days).unwrap_or(30),
            "imports": guard.bundle_imports,
        }),
    )
}

pub(crate) async fn handle_post_bundle_import(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    let req_principal = req.extensions().get::<VerifiedHubPrincipal>().cloned();
    let (_, body) = match read_json_limited(req, MAX_ENROLLMENT_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let bundle_id = body
        .get("bundle_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("");
    if bundle_id.is_empty() || conf != bundle_id {
        return err_resp(&HubError::unprocessable("bundle_confirmation_invalid"));
    }
    let actor = resolve_request_actor(&st, req_principal.as_ref());
    let extends = body
        .get("extends_bundle_id")
        .and_then(Value::as_str)
        .map(String::from);
    let r_start = body.get("recall_sequence_start").and_then(Value::as_u64).unwrap_or(0);
    let r_end = body.get("recall_sequence_end").and_then(Value::as_u64).unwrap_or(r_start);
    let exp_days = body.get("metadata_expiry_days").and_then(Value::as_u64).unwrap_or(30);

    let res = st.mutate_and_persist(|draft| {
        let (verified_export_sha, checksum_count) = verify_offline_bundle_payload(
            draft.catalog_trust.trusted_public_key_b64.as_deref(),
            &body,
            &bundle_id,
        )?;
        let lineage_ok = match (&extends, draft.bundle_imports.last()) {
            (Some(ext), Some(prev)) => prev.bundle_id == *ext,
            (None, _) => true,
            (Some(_), None) => false,
        };
        if !lineage_ok {
            return Err(HubError::unprocessable("bundle_lineage_broken"));
        }
        let prev_end = draft
            .bundle_imports
            .last()
            .map(|b| b.recall_sequence_end)
            .unwrap_or(0);
        let recall_cont = r_start <= prev_end + 1 && r_end >= r_start;
        if !recall_cont {
            return Err(HubError::unprocessable("recall_sequence_gap"));
        }
        let rec = BundleImportRecord {
            bundle_id: bundle_id.clone(),
            extends_bundle_id: extends.clone(),
            catalog_export_sha256: verified_export_sha,
            imported_at: format_utc_rfc3339_now(),
            operator: actor.clone(),
            verification: json!({
                "vendor_signature_verified": true,
                "checksums_matched": true,
                "checksum_count": checksum_count,
                "lineage_verified": lineage_ok,
                "recall_sequence_continuous": recall_cont,
                "configuration_signature_verified": true,
            }),
            contents: json!({
                "releases": body.get("releases").cloned().unwrap_or_else(|| json!([])),
                "channels": body.get("channels").cloned().unwrap_or_else(|| json!({})),
                "recall_notices": body.get("recall_notices").cloned().unwrap_or_else(|| json!([])),
                "image_layer_count": body.get("image_layer_count").and_then(Value::as_u64).unwrap_or(0),
                "configuration_package_count": body.get("configuration_package_count").and_then(Value::as_u64).unwrap_or(0),
                "metadata_expiry_days": exp_days,
            }),
            recall_sequence_end: r_end,
            metadata_expiry_days: exp_days,
        };
        draft.bundle_imports.push(rec.clone());
        LifecycleHubState::append_audit(draft, "bundle_imported", "hub", &bundle_id);
        Ok(rec)
    });
    match res {
        Ok(rec) => json_resp(StatusCode::CREATED, &json!(rec)),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_get_release_hub_connection(
    State(st): State<Arc<LifecycleHubState>>,
) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    json_resp(StatusCode::OK, &json!(guard.release_connection))
}

pub(crate) async fn handle_post_release_hub_connection(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let rev = body.get("revision").and_then(Value::as_u64).unwrap_or(u64::MAX);
    let reason = body.get("reason").and_then(Value::as_str).unwrap_or("").trim();
    let conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("").trim();
    if reason.len() < 3 || conf.is_empty() {
        return err_resp(&HubError::unprocessable("release_hub_endpoint_invalid"));
    }
    let ep_raw = body.get("endpoint").and_then(Value::as_str);
    let norm_ep = match ep_raw {
        Some(s) => {
            let n = match normalize_release_hub_endpoint(s) {
                Ok(n) => n,
                Err(e) => return err_resp(&e),
            };
            if conf != n && conf != s.trim() {
                return err_resp(&HubError::unprocessable(
                    "release_hub_endpoint_confirmation_mismatch",
                ));
            }
            Some(n)
        }
        None => {
            if conf != "reset" {
                return err_resp(&HubError::unprocessable(
                    "release_hub_endpoint_confirmation_mismatch",
                ));
            }
            None
        }
    };
    let res = st.mutate_and_persist(|draft| {
        if draft.release_connection.revision != rev {
            return Err(HubError::conflict("release_hub_endpoint_revision_conflict"));
        }
        draft.release_connection.revision += 1;
        if let Some(ref n) = norm_ep {
            draft.release_connection.endpoint = n.clone();
            draft.release_connection.configured_endpoint = Some(n.clone());
            draft.release_connection.source = String::from("saved");
        } else {
            draft.release_connection.configured_endpoint = None;
            draft.release_connection.endpoint =
                String::from(crate::hub_state::DEFAULT_RELEASE_HUB_ENDPOINT);
            draft.release_connection.source = String::from("local-default");
        }
        let updated = draft.release_connection.clone();
        LifecycleHubState::append_audit(
            draft,
            "release_hub_endpoint_changed",
            "hub",
            &updated.endpoint,
        );
        Ok(updated)
    });
    match res {
        Ok(updated) => json_resp(StatusCode::OK, &json!(updated)),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_release_hub_catalog_preview(
    State(st): State<Arc<LifecycleHubState>>,
) -> Response {
    let (endpoint, enrolled) = match st.data.read() {
        Ok(g) => (
            g.release_connection.endpoint.clone(),
            g.installations.keys().cloned().collect::<Vec<_>>(),
        ),
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let preview =
        fetch_release_hub_catalog_preview(&endpoint, &enrolled, st.dev_channel_enabled).await;
    json_resp(StatusCode::OK, &preview)
}

pub(crate) async fn handle_release_hub_provision(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    let req_principal = req.extensions().get::<VerifiedHubPrincipal>().cloned();
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let actor = resolve_request_actor(&st, req_principal.as_ref());
    let (endpoint, trust_snap) = match st.data.read() {
        Ok(g) => (g.release_connection.endpoint.clone(), g.catalog_trust.clone()),
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let base = endpoint.trim_end_matches('/').to_string();
    let fetched = match fetch_verified_export(&base, &trust_snap).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    match st.mutate_and_persist(|draft| {
        provision_from_release_catalog(
            &st,
            draft,
            &base,
            &fetched.raw,
            &fetched.signature,
            fetched.key_id.as_deref(),
            &actor,
            &body,
            fetched.tuf.as_ref(),
        )
    }) {
        Ok(mut receipt) => {
            if let (Some(obj), Some(report)) = (receipt.as_object_mut(), fetched.tuf_report.clone()) {
                obj.insert(String::from("integrity"), report);
            }
            json_resp(StatusCode::OK, &receipt)
        }
        Err(e) => err_resp(&e),
    }
}

/// A Release Hub export whose signature/pin, freshness, and image digests were verified, plus
/// TUF evidence when a catalog key is pinned.
pub(crate) struct VerifiedExport {
    pub raw: Vec<u8>,
    pub signature: String,
    pub key_id: Option<String>,
    pub tuf: Option<crate::hub_catalog_tuf::TufEvidence>,
    pub tuf_report: Option<Value>,
}

/// Shared fetch + verification used by provision (and mirrored by the live update check).
pub(crate) async fn fetch_verified_export(
    base: &str,
    trust: &crate::hub_state::CatalogTrustState,
) -> Result<VerifiedExport, HubError> {
    let (status, hdrs, bytes) =
        fetch_http_get_bounded(&format!("{base}/v1/catalog/export"), MAX_CATALOG_BYTES).await?;
    if status != 200 {
        return Err(HubError::unavailable("release_hub_unavailable"));
    }
    let cat_doc: Value = serde_json::from_slice(&bytes)
        .map_err(|_| HubError::unavailable("release_hub_invalid_catalog"))?;
    let expires_at = cat_doc.get("expires_at").and_then(Value::as_str).unwrap_or("");
    if parse_rfc3339_to_unix(expires_at).is_none_or(|exp_u| exp_u <= now_unix_secs()) {
        return Err(HubError::conflict("catalog_expired"));
    }
    let signature = hdrs
        .get("x-fdai-export-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let key_id = hdrs
        .get("x-fdai-export-key-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    crate::hub_catalog_tuf::verify_export_against_trust(trust, &bytes, &signature, key_id.as_deref())?;
    if !export_releases_have_valid_digests(&cat_doc) {
        return Err(HubError::unprocessable("invalid_image_digest"));
    }
    let (tuf, tuf_report) = if crate::hub_catalog_tuf::tuf_required(trust) {
        let rev = cat_doc.get("revision").and_then(Value::as_u64).unwrap_or(0);
        match crate::hub_catalog_tuf::fetch_tuf_evidence(base, trust, &sha256_hex(&bytes), rev).await {
            Some((ev, report)) => (Some(ev), Some(report)),
            None => (None, None),
        }
    } else {
        (None, None)
    };
    Ok(VerifiedExport { raw: bytes, signature, key_id, tuf, tuf_report })
}

pub(crate) async fn handle_catalog_trust_get(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    json_resp(StatusCode::OK, &build_catalog_trust_json(&guard))
}

pub(crate) async fn handle_catalog_trust_approve(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    let req_principal = req.extensions().get::<VerifiedHubPrincipal>().cloned();
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let actor = resolve_request_actor(&st, req_principal.as_ref());
    match st.mutate_and_persist(|draft| apply_catalog_trust_approval(draft, &body, &actor)) {
        Ok(resp) => json_resp(StatusCode::OK, &resp),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_catalog_import(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    let req_principal = req.extensions().get::<VerifiedHubPrincipal>().cloned();
    let (_, body) = match read_json_limited(req, MAX_CATALOG_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let (raw_bytes, sig, kid) = match resolve_catalog_import_bytes(&st, &body).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let actor = resolve_request_actor(&st, req_principal.as_ref());
    // W2-9: when a catalog key is pinned, manual imports require verified TUF metadata bound to
    // this exact export — supplied offline as `tuf_metadata` or fetched from the Release Hub.
    let (endpoint, trust_snap) = match st.data.read() {
        Ok(g) => (g.release_connection.endpoint.clone(), g.catalog_trust.clone()),
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let tuf = if crate::hub_catalog_tuf::tuf_required(&trust_snap) {
        let rev = serde_json::from_slice::<Value>(&raw_bytes)
            .ok()
            .and_then(|d| d.get("revision").and_then(Value::as_u64))
            .unwrap_or(0);
        let export_sha = sha256_hex(&raw_bytes);
        match body.get("tuf_metadata").filter(|v| v.is_object()) {
            Some(doc) => Some(
                crate::hub_catalog_tuf::verify_tuf_bundle(doc, &trust_snap, &export_sha, rev, now_unix_secs()).0,
            ),
            None => crate::hub_catalog_tuf::fetch_tuf_evidence(&endpoint, &trust_snap, &export_sha, rev)
                .await
                .map(|(ev, _)| ev),
        }
    } else {
        None
    };
    match st.mutate_and_persist(|draft| {
        let (accepted, plans) = adopt_export_into_state(
            &st,
            draft,
            &raw_bytes,
            &sig,
            kid.as_deref(),
            &actor,
            "manual-import",
            tuf.as_ref(),
        )?;
        let mut out = build_catalog_trust_json(draft);
        if let Some(obj) = out.as_object_mut() {
            obj.insert(String::from("accepted"), json!(accepted));
            obj.insert(String::from("plans"), json!(plans));
        }
        Ok(out)
    }) {
        Ok(out) => json_resp(StatusCode::OK, &out),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_catalog_updates_get(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    json_resp(
        StatusCode::OK,
        &build_update_status_payload(&guard, st.dev_channel_enabled),
    )
}

pub async fn execute_live_update_check(st: &Arc<LifecycleHubState>) -> Result<Value, HubError> {
    let _check = st
        .update_check_lock
        .try_lock()
        .map_err(|_| HubError::conflict("update_check_in_progress"))?;
    let (endpoint, pinned_pk, cur_accepted, trust_snap) = match st.data.read() {
        Ok(g) => (
            g.release_connection.endpoint.clone(),
            g.catalog_trust.trusted_public_key_b64.clone(),
            g.accepted_catalog.clone(),
            g.catalog_trust.clone(),
        ),
        Err(_) => return Err(HubError::unavailable("storage_unavailable")),
    };
    let (status, hdrs, raw_bytes) =
        fetch_http_get_bounded(&format!("{endpoint}/v1/catalog/export"), MAX_CATALOG_BYTES).await?;
    if status != 200 {
        return Err(HubError::unavailable("release_hub_export_unavailable"));
    }
    let sig = hdrs
        .get("x-fdai-export-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let key_id = hdrs
        .get("x-fdai-export-key-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let doc: Value = serde_json::from_slice(&raw_bytes)
        .map_err(|_| HubError::unavailable("invalid_catalog_export"))?;
    let sha = sha256_hex(&raw_bytes);
    let rev = doc.get("revision").and_then(Value::as_u64).unwrap_or(0);
    let expires_at = doc
        .get("expires_at")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let exp_fresh = parse_rfc3339_to_unix(&expires_at).is_some_and(|u| u > now_unix_secs());
    let digests_valid = export_releases_have_valid_digests(&doc);

    let sig_verified =
        crate::hub_catalog_tuf::verify_export_against_trust(&trust_snap, &raw_bytes, &sig, key_id.as_deref()).is_ok();
    let (tuf_evidence, tuf_integrity, tuf_ok) = if crate::hub_catalog_tuf::tuf_required(&trust_snap) {
        match crate::hub_catalog_tuf::fetch_tuf_evidence(&endpoint, &trust_snap, &sha, rev).await {
            Some((ev, report)) => {
                let ok = ev.verified;
                (Some(ev), Some(report), ok)
            }
            None => (None, None, false),
        }
    } else {
        (None, None, sig_verified)
    };
    let revision_ok = cur_accepted
        .as_ref()
        .is_none_or(|c| rev > c.revision || (rev == c.revision && c.sha256.eq_ignore_ascii_case(&sha)));
    let all_verified = sig_verified && tuf_ok && exp_fresh && digests_valid && revision_ok;
    let next_rels = parse_export_releases(&doc);
    let mut next_chs = BTreeMap::new();
    if let Some(co) = doc.get("channels").and_then(Value::as_object) {
        for (c, v) in co {
            if let Some(a) = v.as_array() {
                next_chs.insert(
                    c.clone(),
                    a.iter().filter_map(Value::as_str).map(String::from).collect(),
                );
            }
        }
    }
    let change = compute_catalog_diff(cur_accepted.as_ref(), &next_rels, &next_chs);
    let unchanged = cur_accepted
        .as_ref()
        .is_some_and(|c| c.sha256 == sha && c.revision == rev);
    let outcome = if !all_verified {
        "failed"
    } else if unchanged {
        "unchanged"
    } else {
        "review_required"
    };
    let mut reasons: Vec<&str> = Vec::new();
    if pinned_pk.is_none() && trust_snap.approved_sha256.is_none() {
        reasons.push("catalog_trust_not_configured");
    } else if !sig_verified {
        reasons.push("signature_invalid");
    }
    if !tuf_ok {
        reasons.push("tuf_integrity_failed");
    }
    if !exp_fresh {
        reasons.push("catalog_expired");
    }
    if !digests_valid {
        reasons.push("invalid_image_digest");
    }
    if !revision_ok {
        reasons.push(if cur_accepted.as_ref().is_some_and(|c| c.revision == rev) {
            "catalog_revision_reused"
        } else {
            "catalog_rollback_blocked"
        });
    }
    let candidate = json!({
        "revision": rev,
        "sha256": sha,
        "expires_at": expires_at,
        "signature_verified": sig_verified,
        "key_id": key_id,
        "accepted_revision": cur_accepted.as_ref().map(|c| c.revision),
        "decision": {"allow": all_verified, "reasons": reasons},
        "change": change,
        "integrity": tuf_integrity,
    });
    let mut check_rec = json!({
        "checked_at": format_utc_rfc3339_now(),
        "outcome": outcome,
        "detail": if all_verified { "Catalog export and TUF roles verified." } else { "Catalog signature, trust pin, or TUF verification failed." },
        "candidate": candidate,
        "plans": [],
        "integrity": tuf_integrity,
    });
    st.mutate_and_persist(|draft| {
        draft.last_update_check = Some(check_rec.clone());
        if all_verified {
            draft.pending_candidate_export = Some(json!({
                "revision": rev,
                "sha256": sha,
                "raw": String::from_utf8_lossy(&raw_bytes).to_string(),
                "signature": sig,
                "key_id": key_id,
                "tuf": tuf_evidence,
            }));
        }
        Ok(())
    })?;
    if let Some(observation) = crate::customer_enrollment::report_on_update_check(st, &endpoint).await {
        let _ = st.mutate_and_persist(|draft| {
            let still_current = draft.last_update_check.as_ref() == Some(&check_rec);
            check_rec["customer_observation"] = observation.clone();
            if still_current {
                draft.last_update_check = Some(check_rec.clone());
            }
            Ok(())
        });
    }
    Ok(check_rec)
}

pub(crate) async fn handle_catalog_updates_check(
    State(st): State<Arc<LifecycleHubState>>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_mutation_origin(&headers, &st.remote_policy) {
        return err_resp(&e);
    }
    let Ok(_permit) = st.op_semaphore.try_acquire() else {
        return err_resp(&HubError::new(429, "too_many_requests"));
    };
    match execute_live_update_check(&st).await {
        Ok(rec) => json_resp(StatusCode::OK, &rec),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_catalog_updates_apply(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    let req_principal = req.extensions().get::<VerifiedHubPrincipal>().cloned();
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let req_rev = body.get("revision").and_then(Value::as_u64).unwrap_or(u64::MAX);
    let req_sha = body.get("sha256").and_then(Value::as_str).unwrap_or("");
    let actor = resolve_request_actor(&st, req_principal.as_ref());
    match st.mutate_and_persist(|draft| {
        let Some(cand) = draft.pending_candidate_export.clone() else {
            return Err(HubError::conflict("no_pending_candidate"));
        };
        let c_rev = cand.get("revision").and_then(Value::as_u64).unwrap_or(0);
        let c_sha = cand.get("sha256").and_then(Value::as_str).unwrap_or("");
        if c_rev != req_rev || c_sha != req_sha {
            return Err(HubError::conflict("candidate_mismatch"));
        }
        let raw = cand.get("raw").and_then(Value::as_str).unwrap_or("");
        let sig = cand.get("signature").and_then(Value::as_str).unwrap_or("");
        let kid = cand.get("key_id").and_then(Value::as_str);
        let tuf: Option<crate::hub_catalog_tuf::TufEvidence> = cand
            .get("tuf")
            .filter(|v| !v.is_null())
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let (_accepted, plans) = adopt_export_into_state(
            &st,
            draft,
            raw.as_bytes(),
            sig,
            kid,
            &actor,
            "operator-apply",
            tuf.as_ref(),
        )?;
        let rec = json!({
            "checked_at": format_utc_rfc3339_now(),
            "outcome": "adopted",
            "detail": format!("Adopted catalog revision {c_rev}."),
            "candidate": Value::Null,
            "plans": plans,
        });
        draft.last_update_check = Some(rec.clone());
        draft.pending_candidate_export = None;
        Ok(rec)
    }) {
        Ok(rec) => json_resp(StatusCode::OK, &rec),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_catalog_releases(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let rels: Vec<Value> = guard
        .accepted_catalog
        .as_ref()
        .map(|c| {
            let mut sorted: Vec<&crate::hub_state::AcceptedCatalogRelease> =
                c.releases.iter().collect();
            sorted.sort_by(|a, b| crate::hub_state::compare_semver(&b.release_id, &a.release_id));
            sorted
                .into_iter()
                .filter_map(|r| {
                    let mut channels: Vec<String> = r
                        .channels
                        .iter()
                        .filter(|ch| st.dev_channel_enabled || !ch.eq_ignore_ascii_case("DEV"))
                        .cloned()
                        .collect();
                    crate::hub_catalog::sort_channels_in_place(&mut channels);
                    if !st.dev_channel_enabled && !r.channels.is_empty() && channels.is_empty() {
                        return None;
                    }
                    let mut installed_ids: Vec<String> = Vec::new();
                    let mut targeted_ids: Vec<String> = Vec::new();
                    for inst in guard.installations.values() {
                        if inst.current_release.as_deref() == Some(r.release_id.as_str()) {
                            installed_ids.push(inst.installation_id.clone());
                        }
                        let open_target = guard
                            .plans
                            .values()
                            .find(|p| p.installation_id == inst.installation_id && p.is_open())
                            .map(|p| p.target_release_id.as_str())
                            .or_else(|| {
                                inst.last_evaluation
                                    .as_ref()
                                    .and_then(|e| e.target_release_id.as_deref())
                            });
                        if open_target == Some(r.release_id.as_str()) {
                            targeted_ids.push(inst.installation_id.clone());
                        }
                    }
                    let mut val = serde_json::to_value(r).unwrap_or_else(|_| json!({}));
                    if let Some(obj) = val.as_object_mut() {
                        obj.insert(String::from("channels"), json!(channels));
                        obj.insert(String::from("installed_count"), json!(installed_ids.len()));
                        obj.insert(String::from("targeted_count"), json!(targeted_ids.len()));
                        obj.insert(
                            String::from("installed_installation_ids"),
                            json!(installed_ids),
                        );
                        obj.insert(
                            String::from("targeted_installation_ids"),
                            json!(targeted_ids),
                        );
                    }
                    Some(val)
                })
                .collect()
        })
        .unwrap_or_default();
    json_resp(
        StatusCode::OK,
        &json!({
            "dev_channel_enabled": st.dev_channel_enabled,
            "allowed_channels": st.allowed_channels(),
            "releases": rels,
        }),
    )
}

pub(crate) async fn handle_update_installation_channel(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let channel = body.get("channel").and_then(Value::as_str).unwrap_or("").trim();
    if channel.is_empty()
        || channel.len() > 64
        || !channel
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return err_resp(&HubError::unprocessable("invalid_channel"));
    }
    if !st.is_channel_allowed(channel) {
        return err_resp(&HubError::new(403, "dev_channel_requires_vendor_key"));
    }
    let version_range = body
        .get("version_range")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64);
    match st.mutate_and_persist(|draft| {
        {
            let Some(inst) = draft.installations.get_mut(&inst_id) else {
                return Err(HubError::not_found("unknown_installation"));
            };
            inst.channel = channel.to_string();
            if let Some(vr) = version_range {
                inst.version_range = vr.to_string();
            }
        }
        let _ = st.evaluate_and_plan_locked(draft, &inst_id);
        LifecycleHubState::append_audit(draft, "installation.channel_updated", &inst_id, channel);
        let detail = draft
            .installations
            .get(&inst_id)
            .map(|i| LifecycleHubState::build_installation_detail(draft, i))
            .unwrap_or_else(|| json!({}));
        Ok(detail)
    }) {
        Ok(detail) => json_resp(StatusCode::OK, &detail),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_local_channels_get(State(st): State<Arc<LifecycleHubState>>) -> Response {
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    json_resp(StatusCode::OK, &json!({"channels": guard.local_channels}))
}

pub(crate) async fn handle_local_channels_post(
    State(st): State<Arc<LifecycleHubState>>,
    req: Request,
) -> Response {
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let ch = body.get("channel").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let rel_id = body.get("release_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let conf = body.get("confirmation").and_then(Value::as_str).unwrap_or("");
    if ch.is_empty() || ch.len() > 64 || rel_id.is_empty() || conf != ch {
        return err_resp(&HubError::unprocessable("local_channel_invalid"));
    }
    match st.mutate_and_persist(|draft| {
        let Some(ref cat) = draft.accepted_catalog else {
            return Err(HubError::unavailable("catalog_not_configured"));
        };
        let eligible = cat.releases.iter().any(|r| r.release_id == rel_id && !r.recalled);
        if !eligible {
            return Err(HubError::conflict("release_not_eligible"));
        }
        let list = draft.local_channels.entry(ch.clone()).or_default();
        if !list.contains(&rel_id) {
            list.push(rel_id.clone());
        }
        LifecycleHubState::append_audit(
            draft,
            "local_channel_updated",
            "hub",
            &format!("{ch}:{rel_id}"),
        );
        Ok(draft.local_channels.clone())
    }) {
        Ok(chs) => json_resp(StatusCode::OK, &json!({"channels": chs})),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_recompute(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_mutation_origin(&headers, &st.remote_policy) {
        return err_resp(&e);
    }
    match st.mutate_and_persist(|draft| st.evaluate_and_plan_locked(draft, &inst_id)) {
        Ok(eval) => json_resp(StatusCode::OK, &json!(eval)),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_config_keys_status(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
) -> Response {
    if !is_valid_installation_id(&inst_id) {
        return err_resp(&HubError::unprocessable("installation_id_invalid"));
    }
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let val = guard
        .configuration_keys
        .get(&inst_id)
        .cloned()
        .unwrap_or_else(|| json!({"installation_id": inst_id, "keys": [], "pending": []}));
    json_resp(StatusCode::OK, &val)
}

pub(crate) async fn handle_config_keys_op(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath((inst_id, op)): AxPath<(String, String)>,
    req: Request,
) -> Response {
    if !is_valid_installation_id(&inst_id) || !is_valid_op_name(&op) {
        return err_resp(&HubError::unprocessable("installation_id_or_op_invalid"));
    }
    let (_, body) = match read_json_limited(req, MAX_APPROVAL_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let dig = sha256_hex(&canonical_json_bytes(&Value::Object(body)));
    match st.mutate_and_persist(|draft| {
        if !draft.configuration_keys.contains_key(&inst_id)
            && draft.configuration_keys.len() >= MAX_AUX_MAP_ENTRIES
        {
            return Err(HubError::new(429, "map_capacity_exceeded"));
        }
        draft.configuration_keys.insert(
            inst_id.clone(),
            json!({
                "installation_id": inst_id,
                "last_operation": op,
                "request_digest": dig,
                "updated_at": format_utc_rfc3339_now()
            }),
        );
        LifecycleHubState::append_audit(draft, "configuration_key_op", &inst_id, &op);
        Ok(())
    }) {
        Ok(()) => json_resp(StatusCode::ACCEPTED, &json!({"request_digest": dig})),
        Err(e) => err_resp(&e),
    }
}

pub(crate) async fn handle_config_read(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath(inst_id): AxPath<String>,
) -> Response {
    if !is_valid_installation_id(&inst_id) {
        return err_resp(&HubError::unprocessable("installation_id_invalid"));
    }
    let guard = match st.data.read() {
        Ok(g) => g,
        Err(_) => return err_resp(&HubError::unavailable("storage_unavailable")),
    };
    let val = guard
        .configurations
        .get(&inst_id)
        .cloned()
        .unwrap_or_else(|| json!({"installation_id": inst_id, "revisions": []}));
    json_resp(StatusCode::OK, &val)
}

pub(crate) async fn handle_config_op(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath((inst_id, op)): AxPath<(String, String)>,
    req: Request,
) -> Response {
    if !is_valid_installation_id(&inst_id) || !is_valid_op_name(&op) {
        return err_resp(&HubError::unprocessable("installation_id_or_op_invalid"));
    }
    let (_, body) = match read_json_limited(req, MAX_STATE_BYTES, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let dig = sha256_hex(&canonical_json_bytes(&Value::Object(body)));
    match st.mutate_and_persist(|draft| {
        if !draft.configurations.contains_key(&inst_id)
            && draft.configurations.len() >= MAX_AUX_MAP_ENTRIES
        {
            return Err(HubError::new(429, "map_capacity_exceeded"));
        }
        draft.configurations.insert(
            inst_id.clone(),
            json!({
                "installation_id": inst_id,
                "operation": op,
                "digest": dig,
                "updated_at": format_utc_rfc3339_now()
            }),
        );
        LifecycleHubState::append_audit(draft, "configuration_import_op", &inst_id, &op);
        Ok(())
    }) {
        Ok(()) => json_resp(StatusCode::ACCEPTED, &json!({"digest": dig, "operation": op})),
        Err(e) => err_resp(&e),
    }
}

/// Domain tag prefixed to every native-op receipt signature (W2-8).
pub const NATIVE_OP_SIGNING_DOMAIN: &str = "fdai.hub.native-op.v1\n";

/// Exact bytes the Hub signs for a native-op receipt:
/// `NATIVE_OP_SIGNING_DOMAIN || canonical_json({installation_id, operation, digest, recorded_at})`.
#[must_use]
pub fn native_op_signing_input(inst_id: &str, op: &str, digest: &str, recorded_at: &str) -> Vec<u8> {
    let mut msg = NATIVE_OP_SIGNING_DOMAIN.as_bytes().to_vec();
    msg.extend_from_slice(&canonical_json_bytes(&json!({
        "installation_id": inst_id,
        "operation": op,
        "digest": digest,
        "recorded_at": recorded_at,
    })));
    msg
}

pub(crate) async fn handle_native_op(
    State(st): State<Arc<LifecycleHubState>>,
    AxPath((inst_id, op)): AxPath<(String, String)>,
    req: Request,
) -> Response {
    if !is_valid_installation_id(&inst_id) {
        return err_resp(&HubError::unprocessable("installation_id_invalid"));
    }
    if !matches!(
        op.as_str(),
        "native-proofs"
            | "native-ownership"
            | "native-transition-approval"
            | "native-transition-completion"
            | "native-transition-state-reconciliation-approval"
            | "native-transition-state-reconciliation"
    ) {
        return err_resp(&HubError::not_found("not_found"));
    }
    let (_, body) = match read_json_limited(req, 192 * 1024, &st.remote_policy).await {
        Ok(v) => v,
        Err(e) => return err_resp(&e),
    };
    let dig = sha256_hex(&canonical_json_bytes(&Value::Object(body)));
    let recorded_at = format_utc_rfc3339_now();
    // W2-8: domain-separated receipt signature so a native-op receipt can never be confused with
    // (or replayed as) a Hub plan / entitlement signature over attacker-chosen bytes.
    let signing_input = native_op_signing_input(&inst_id, &op, &dig, &recorded_at);
    let sig = st.sign_b64(&signing_input);
    let rec = json!({
        "installation_id": inst_id,
        "operation": op,
        "digest": dig,
        "signature": sig,
        "signature_domain": NATIVE_OP_SIGNING_DOMAIN.trim_end(),
        "recorded_at": recorded_at
    });
    let map_key = format!("{inst_id}:{op}");
    match st.mutate_and_persist(|draft| {
        if !draft.native_ownership.contains_key(&map_key)
            && draft.native_ownership.len() >= MAX_AUX_MAP_ENTRIES
        {
            return Err(HubError::new(429, "map_capacity_exceeded"));
        }
        draft.native_ownership.insert(map_key.clone(), rec.clone());
        LifecycleHubState::append_audit(draft, "native_ownership_op", &inst_id, &op);
        Ok(())
    }) {
        Ok(()) => json_resp(StatusCode::OK, &rec),
        Err(e) => err_resp(&e),
    }
}
