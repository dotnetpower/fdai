// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Submodule `workflow_drafts` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub async fn save_workflow_draft(
    db: &DbHandle,
    body: &Value,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let raw_name = body
        .get("workflow_name")
        .or_else(|| body.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !is_valid_workflow_slug(raw_name) {
        return Err((
            400,
            json!({ "code": "invalid_workflow_name", "message": "Workflow name allows only ASCII letters, digits, hyphens, underscores, and dots (max 96 chars)." }),
        ));
    }
    let raw_version = body
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("1.0.0")
        .trim();
    if !is_valid_workflow_version(raw_version) {
        return Err((
            400,
            json!({ "code": "invalid_workflow_version", "message": "Workflow version allows only ASCII letters, digits, dots, hyphens, and underscores (max 32 chars)." }),
        ));
    }
    let req_mode = body
        .get("default_mode")
        .or_else(|| body.get("mode"))
        .and_then(Value::as_str)
        .unwrap_or("shadow")
        .trim()
        .to_ascii_lowercase();
    if req_mode != "shadow" {
        return Err((
            409,
            json!({ "code": "shadow_mode_locked_for_drafts", "message": "Under constitutional policy, all saved workflow drafts must remain locked in 'shadow' mode." }),
        ));
    }
    let steps = body
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if steps.is_empty() || steps.len() > MAX_WORKFLOW_STEPS {
        return Err((
            400,
            json!({ "code": "invalid_steps_count", "message": "Workflow must contain between 1 and 16 steps." }),
        ));
    }
    let desc_raw = body
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let (desc_masked, _) = mask_sensitive_text(desc_raw);
    let anti_raw = body.get("anti_scope").and_then(Value::as_str).unwrap_or("");
    let (anti_masked, _) = mask_sensitive_text(anti_raw);

    let mut seen_step_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut sanitized_steps: Vec<Value> = Vec::with_capacity(steps.len());
    for (i, s) in steps.into_iter().take(MAX_WORKFLOW_STEPS).enumerate() {
        let sid_raw = s
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if sid_raw.is_empty() || !is_valid_workflow_slug(sid_raw) {
            return Err((
                400,
                json!({ "code": "invalid_step_id", "message": format!("Step #{} ID is empty or contains disallowed characters.", i + 1) }),
            ));
        }
        let sid_norm = utf8_truncate(sid_raw, 64);
        if !seen_step_ids.insert(sid_norm.to_ascii_lowercase()) {
            return Err((
                400,
                json!({ "code": "duplicate_step_id", "message": format!("Duplicate step ID '{}' is not allowed.", sid_norm) }),
            ));
        }
        let kind_raw = s
            .get("kind")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if !is_valid_workflow_step_kind(kind_raw) {
            return Err((
                400,
                json!({ "code": "invalid_workflow_step_kind", "message": format!("Disallowed step kind '{}' (only gate, approval, action, verify, audit are allowed).", kind_raw) }),
            ));
        }
        let kind = kind_raw.to_ascii_lowercase();
        let title_raw = s.get("title").and_then(Value::as_str).unwrap_or("");
        let (title_m, _) = mask_sensitive_text(title_raw);
        let mut obj = Map::new();
        obj.insert("id".to_string(), json!(sid_norm));
        obj.insert("order".to_string(), json!(i + 1));
        obj.insert("kind".to_string(), json!(&kind));
        obj.insert("title".to_string(), json!(utf8_truncate(&title_m, 120)));

        for strict_ref_k in [
            "gate_ref",
            "action_type_ref",
            "verify_ref",
            "target_resource_ref",
        ] {
            if let Some(v) = s
                .get(strict_ref_k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                if !is_safe_workflow_ref(v) {
                    return Err((
                        400,
                        json!({ "code": "invalid_workflow_ref", "message": format!("Step '{}' field {} must not contain wildcards ('*'), path traversal ('..'), or control characters.", sid_raw, strict_ref_k) }),
                    ));
                }
                let (vm, _) = mask_sensitive_text(v);
                obj.insert(strict_ref_k.to_string(), json!(utf8_truncate(&vm, 200)));
            }
        }
        for opt_k in ["approval_role", "notes"] {
            if let Some(v) = s
                .get(opt_k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty())
            {
                let cleaned: String = v.chars().filter(|c| !c.is_control()).collect();
                let (vm, _) = mask_sensitive_text(&cleaned);
                obj.insert(opt_k.to_string(), json!(utf8_truncate(&vm, 200)));
            }
        }
        if let Some(q) = s.get("quorum").and_then(Value::as_u64) {
            obj.insert("quorum".to_string(), json!(q.clamp(1, 5)));
        }
        if let Some(t) = s.get("timeout_seconds").and_then(Value::as_u64) {
            obj.insert("timeout_seconds".to_string(), json!(t.clamp(60, 86_400)));
        }
        if kind == "approval" {
            obj.insert("no_self_approval".to_string(), json!(true));
        }
        sanitized_steps.push(Value::Object(obj));
    }

    let trigger_val = sanitize_workflow_trigger(body.get("trigger"));
    let promo_val = sanitize_workflow_promotion_gate(body.get("promotion_gate"));

    let step_ids: Vec<String> = sanitized_steps
        .iter()
        .filter_map(|s| s.get("id").and_then(Value::as_str).map(String::from))
        .collect();
    let wf_doc = json!({
        "schema_version": "1.0.0",
        "name": raw_name,
        "version": raw_version,
        "description": utf8_truncate(&desc_masked, 500),
        "default_mode": "shadow",
        "trigger": trigger_val,
        "promotion_gate": promo_val,
        "steps": sanitized_steps,
        "anti_scope": utf8_truncate(&anti_masked, 600)
    });
    let validation = validate_workflow_draft_static(&wf_doc);
    let validation_passed = validation
        .get("static_validation_passed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let order_passed = validation
        .get("approval_before_action")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !validation_passed || !order_passed {
        return Err((
            422,
            json!({
                "code": "workflow_safety_invariant_failed",
                "message": "Cannot save shadow draft: 7 safeguards or approval-before-action ordering invariants are not satisfied.",
                "validation": validation
            }),
        ));
    }

    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL ledger is not configured." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "Cannot save workflow drafts in read-only mode." }),
        ));
    }

    let draft_id = body
        .get("draft_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_workflow_slug(s))
        .map(String::from)
        .unwrap_or_else(|| format!("draft-{raw_name}"));

    let _guard = WORKFLOW_DRAFTS_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let mut drafts = load_workflow_drafts_map(db).await;
    if !drafts.contains_key(&draft_id) && drafts.len() >= MAX_WORKFLOW_DRAFTS {
        return Err((
            400,
            json!({ "code": "workflow_draft_limit_reached", "message": "Maximum user workflow drafts limit (128) reached." }),
        ));
    }
    let prev_rev = drafts
        .get(&draft_id)
        .and_then(|d| d.get("revision"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if let Some(expected_rev) = body.get("expected_revision").and_then(Value::as_u64) {
        if expected_rev != prev_rev {
            return Err((
                409,
                json!({
                    "code": "workflow_draft_revision_conflict",
                    "message": format!("Draft was updated in another session (expected rev #{expected_rev}, current rev #{prev_rev}). Refresh and save again."),
                    "current_revision": prev_rev
                }),
            ));
        }
    }
    let next_rev = prev_rev + 1;
    let now_iso = format_utc_now_iso();
    let created_at_val = drafts
        .get(&draft_id)
        .and_then(|d| d.get("created_at"))
        .cloned()
        .unwrap_or_else(|| json!(&now_iso));
    let record = json!({
        "definition_id": draft_id,
        "draft_id": draft_id,
        "workflow_name": raw_name,
        "workflow_version": raw_version,
        "revision": next_rev,
        "origin": "operator-draft",
        "visibility": "workspace",
        "lifecycle": "shadow",
        "shadow_locked": true,
        "editable": true,
        "owner_ref": utf8_truncate(actor.trim(), 96),
        "step_count": step_ids.len(),
        "step_ids": step_ids,
        "workflow_document": wf_doc,
        "static_validation": validation.clone(),
        "updated_at": &now_iso,
        "created_at": created_at_val,
        "execution_authority": false
    });
    drafts.insert(draft_id.clone(), record.clone());
    let payload = json!({
        "schema_version": "1.0.0",
        "updated_at": &now_iso,
        "draft_count": drafts.len(),
        "drafts": drafts
    });
    db.execute_audited_kv_mutation(
        WORKFLOW_DRAFTS_KV_KEY,
        &payload.to_string(),
        actor,
        "governance.workflow.draft.save",
        idempotency_key,
    )
    .await
    .map_err(|_| {
        (
            500,
            json!({ "code": "workflow_draft_persist_failed", "message": "Failed to save workflow draft." }),
        )
    })?;
    Ok(json!({
        "persisted": true,
        "execution_authority": false,
        "draft": record,
        "validation": validation
    }))
}

pub async fn delete_workflow_draft(
    db: &DbHandle,
    draft_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let clean_id = draft_id.trim();
    if !is_valid_workflow_slug(clean_id) {
        return Err((
            400,
            json!({ "code": "invalid_draft_id", "message": "Invalid workflow draft ID." }),
        ));
    }
    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL ledger is not configured." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "Cannot delete workflow drafts in read-only mode." }),
        ));
    }
    let _guard = WORKFLOW_DRAFTS_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let mut drafts = load_workflow_drafts_map(db).await;
    let Some(existing) = drafts.get(clean_id) else {
        return Err((
            404,
            json!({ "code": "workflow_draft_not_found", "message": "Workflow draft to delete was not found." }),
        ));
    };
    let origin = existing.get("origin").and_then(Value::as_str).unwrap_or("");
    if origin != "operator-draft" {
        return Err((
            403,
            json!({ "code": "workflow_draft_not_deletable", "message": "Only operator-created drafts (operator-draft) can be deleted." }),
        ));
    }
    drafts.remove(clean_id);
    let now_iso = format_utc_now_iso();
    let payload = json!({
        "schema_version": "1.0.0",
        "updated_at": now_iso,
        "draft_count": drafts.len(),
        "drafts": drafts
    });
    db.execute_audited_kv_mutation(
        WORKFLOW_DRAFTS_KV_KEY,
        &payload.to_string(),
        actor,
        "governance.workflow.draft.delete",
        idempotency_key,
    )
    .await
    .map_err(|_| {
        (
            500,
            json!({ "code": "workflow_draft_delete_failed", "message": "Failed to delete workflow draft." }),
        )
    })?;
    Ok(json!({
        "deleted": true,
        "draft_id": clean_id,
        "execution_authority": false
    }))
}

pub async fn fetch_workflows(
    db: &DbHandle,
    mode_filter: Option<&str>,
    template_filter: Option<&str>,
) -> Value {
    let mut clauses: Vec<String> = Vec::new();
    if let Some(m) = clean_opt(mode_filter) {
        clauses.push(format!(
            "lower(lifecycle) = {}",
            pg_quote_literal(&m.to_ascii_lowercase())
        ));
    }
    if let Some(t) = clean_opt(template_filter) {
        let pat = quote_like_contains(t);
        clauses.push(format!(
            "(workflow_name ILIKE {pat} ESCAPE '\\' OR definition_id ILIKE {pat} ESCAPE '\\')"
        ));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT definition_id, workflow_name, workflow_version, origin, visibility, lifecycle, \
         COALESCE(owner_ref, 'system'), COALESCE(workflow_document::text, '{{}}'), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM workflow_definition {where_sql} \
         ORDER BY workflow_name ASC LIMIT 100"
    );
    let (res, drafts_map) =
        tokio::join!(db.query_single_readonly(&sql), load_workflow_drafts_map(db),);
    let mode_low = clean_opt(mode_filter).map(str::to_ascii_lowercase);
    let tmpl_low = clean_opt(template_filter).map(str::to_ascii_lowercase);
    let mut workflows =
        Vec::with_capacity(drafts_map.len() + res.as_ref().map_or(0, |r| r.rows.len()));
    let mut user_drafts_count = 0usize;
    for draft in drafts_map.values() {
        let lc = draft
            .get("lifecycle")
            .and_then(Value::as_str)
            .unwrap_or("shadow")
            .to_ascii_lowercase();
        let nm = draft
            .get("workflow_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let did = draft
            .get("definition_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(ref mf) = mode_low {
            if lc != *mf {
                continue;
            }
        }
        if let Some(ref tf) = tmpl_low {
            if !nm.contains(tf.as_str()) && !did.contains(tf.as_str()) {
                continue;
            }
        }
        user_drafts_count += 1;
        workflows.push(draft.clone());
    }
    let (upstream_catalog_measured, catalog_workflows_count) = match res {
        Ok(res) => {
            let mut cat_cnt = 0usize;
            for row in &res.rows {
                let def_id = cell_str(row, 0);
                let name = cell_str(row, 1);
                let version = cell_str(row, 2);
                let origin = cell_str(row, 3);
                let visibility = cell_str(row, 4);
                let lifecycle = cell_str(row, 5);
                let owner_ref = cell_str(row, 6);
                let doc_raw = cell_str(row, 7);
                let created_at = cell_str(row, 8);
                let doc_val: Value = serde_json::from_str(&doc_raw).unwrap_or_else(|_| json!({}));
                let steps = doc_val
                    .get("steps")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let step_names: Vec<String> = steps
                    .iter()
                    .filter_map(|s| s.get("id").and_then(Value::as_str).map(String::from))
                    .collect();
                let static_val = validate_workflow_draft_static(&doc_val);
                cat_cnt += 1;
                workflows.push(json!({
                    "definition_id": def_id,
                    "workflow_name": name,
                    "workflow_version": version,
                    "origin": origin,
                    "visibility": visibility,
                    "lifecycle": lifecycle,
                    "shadow_locked": lifecycle.eq_ignore_ascii_case("shadow"),
                    "editable": false,
                    "owner_ref": owner_ref,
                    "step_count": steps.len(),
                    "step_ids": step_names,
                    "workflow_document": doc_val,
                    "static_validation": static_val,
                    "created_at": created_at,
                    "execution_authority": false
                }));
            }
            (true, cat_cnt)
        }
        Err(_) => {
            if workflows.is_empty() {
                return db.not_measured(
                    "governance",
                    "/api/v1/governance/workflows",
                    "postgres_unreachable",
                );
            }
            (false, 0)
        }
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "upstream_catalog_measured": upstream_catalog_measured,
        "total": workflows.len(),
        "user_drafts_count": user_drafts_count,
        "catalog_workflows_count": catalog_workflows_count,
        "workflows": workflows,
        "items": workflows,
        "execution_authority": false
    })
}

pub async fn fetch_knowledge(db: &DbHandle, provider_filter: Option<&str>) -> Value {
    let doc_cnt_sql = "SELECT count(*) FROM catalog_search_generation_document";
    let src_cnt_sql = "SELECT count(*) FROM document_knowledge_source";
    let src_rows_sql = "SELECT source_id, revision, left(registry_digest, 24), \
                        COALESCE(NULLIF(payload->>'provider', ''), 'github'), \
                        COALESCE(NULLIF(payload->>'repository', ''), NULLIF(payload->>'repo', ''), source_id), \
                        COALESCE(NULLIF(payload->>'branch', ''), 'main'), \
                        COALESCE(payload->>'commit_sha', ''), \
                        COALESCE(NULLIF(payload->>'status', ''), 'observed') \
                        FROM document_knowledge_source \
                        ORDER BY revision DESC, source_id ASC LIMIT 20";
    let ver_cnt_sql = "SELECT count(*) FROM document_version";
    let chunk_cnt_sql = "SELECT count(*) FROM knowledge_chunk";
    let fw_sql = "SELECT key, length(value::text) FROM state_kv \
                  WHERE key IN ('operator-projection:workflow:best-practice.list', \
                                'operator-projection:workflow:caf.list', \
                                'operator-projection:workflow:mcsb.list', \
                                'operator-projection:workflow:wara.list')";
    let cat_items_sql = "SELECT rule_id, document_kind, ordinal, left(COALESCE(text, ''), 300) \
                         FROM catalog_search_generation_document \
                         ORDER BY ordinal ASC LIMIT 8";

    let (d_res, s_res, sr_res, v_res, c_res, fw_res, cat_res) = tokio::join!(
        db.query_single_readonly(doc_cnt_sql),
        db.query_single_readonly(src_cnt_sql),
        db.query_single_readonly(src_rows_sql),
        db.query_single_readonly(ver_cnt_sql),
        db.query_single_readonly(chunk_cnt_sql),
        db.query_single_readonly(fw_sql),
        db.query_single_readonly(cat_items_sql),
    );
    let Ok(dq) = d_res else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/knowledge",
            "postgres_unreachable",
        );
    };

    let catalog_doc_count = dq.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let source_count = s_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);
    let source_rows: Vec<Value> = sr_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "source_id": cell_str(row, 0),
                        "revision": cell_i64(row, 1).unwrap_or(0),
                        "registry_digest": cell_str(row, 2),
                        "provider": cell_str(row, 3),
                        "repository": cell_str(row, 4),
                        "branch": cell_str(row, 5),
                        "commit_sha": cell_str(row, 6),
                        "status": cell_str(row, 7)
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let version_count = v_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);
    let chunk_count = c_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);

    let framework_projections: Vec<Value> = fw_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "key": cell_str(row, 0),
                        "bytes": cell_i64(row, 1),
                        "status": "measured"
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let recent_catalog_items: Vec<Value> = cat_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    let rule_id = cell_str(row, 0);
                    let kind = cell_str(row, 1);
                    let ord = cell_i64(row, 2);
                    let text = cell_str(row, 3);
                    let lines: Vec<&str> = text
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect();
                    let rtype = lines.get(1).copied().unwrap_or("azure-resource");
                    let cat = lines.get(2).copied().unwrap_or("general");
                    let sev = lines.get(3).copied().unwrap_or("medium");
                    let title = lines.get(4).copied().unwrap_or(&rule_id);
                    let excerpt = if lines.len() > 5 {
                        lines[5..].join("\n")
                    } else {
                        text.clone()
                    };
                    let collection_name = match cat {
                        "reliability" | "resilience" | "operations" => "sre-runbooks",
                        "security" | "governance" | "config_drift" => "arch-guides",
                        _ => "handover",
                    };
                    let stable_id = if !rule_id.trim().is_empty() {
                        format!("doc:{}", rule_id.trim())
                    } else {
                        format!("doc-{}", ord.unwrap_or(0))
                    };
                    json!({
                        "id": stable_id,
                        "rule_id": rule_id,
                        "document_kind": kind,
                        "ordinal": ord,
                        "title": humanize_governance_doc_title_ko(title, &rule_id, rtype),
                        "raw_title": title,
                        "collection": collection_name,
                        "collection_label": collection_label_ko(collection_name),
                        "resource_type": rtype,
                        "category": cat,
                        "severity": sev,
                        "excerpt": excerpt
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let github_items: Vec<Value> = source_rows
        .iter()
        .filter(|s| {
            s.get("provider")
                .and_then(Value::as_str)
                .unwrap_or("github")
                .eq_ignore_ascii_case("github")
        })
        .cloned()
        .collect();
    let gitlab_items: Vec<Value> = source_rows
        .iter()
        .filter(|s| {
            s.get("provider")
                .and_then(Value::as_str)
                .unwrap_or("")
                .eq_ignore_ascii_case("gitlab")
        })
        .cloned()
        .collect();
    let ado_items: Vec<Value> = source_rows
        .iter()
        .filter(|s| {
            let p = s.get("provider").and_then(Value::as_str).unwrap_or("");
            p.eq_ignore_ascii_case("azure-devops") || p.eq_ignore_ascii_case("azure_devops")
        })
        .cloned()
        .collect();

    let github_connected = !github_items.is_empty()
        || (source_count > 0 && gitlab_items.is_empty() && ado_items.is_empty());

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "provider_filter": clean_opt(provider_filter),
        "cloud_knowledge": {
            "catalog_documents": catalog_doc_count,
            "document_versions": version_count,
            "knowledge_chunks": chunk_count,
            "framework_projection_count": framework_projections.len(),
            "framework_projections": framework_projections,
            "recent_catalog_items": recent_catalog_items
        },
        "github_sources": {
            "connected": github_connected,
            "source_count": if !github_items.is_empty() { github_items.len() as i64 } else { source_count },
            "sources": github_items
        },
        "gitlab_sources": {
            "connected": !gitlab_items.is_empty(),
            "source_count": gitlab_items.len(),
            "sources": gitlab_items
        },
        "azure_devops_sources": {
            "connected": !ado_items.is_empty(),
            "source_count": ado_items.len(),
            "sources": ado_items
        },
        "provider_states": {
            "documents": if catalog_doc_count > 0 { "measured" } else { "not-connected" },
            "github": if github_connected { "measured" } else { "not-connected" },
            "gitlab": if !gitlab_items.is_empty() { "measured" } else { "not-connected" },
            "azure_devops": if !ado_items.is_empty() { "measured" } else { "not-connected" }
        }
    })
}

pub(super) fn framework_domain_label_ko(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "am" => "자산 관리 (AM)".to_string(),
        "ns" => "네트워크 보안 (NS)".to_string(),
        "im" => "ID 관리 (IM)".to_string(),
        "pa" => "권한 접근 (PA)".to_string(),
        "dp" => "데이터 보호 (DP)".to_string(),
        "lt" => "로깅·위협 탐지 (LT)".to_string(),
        "ir" => "사고 대응 (IR)".to_string(),
        "pv" => "상태·취약점 관리 (PV)".to_string(),
        "es" => "엔드포인트 보안 (ES)".to_string(),
        "br" => "백업·복구 (BR)".to_string(),
        "ds" => "DevOps 보안 (DS)".to_string(),
        "gs" => "거버넌스·전략 (GS)".to_string(),
        "methodology" => "클라우드 도입 방법론".to_string(),
        "landing_zone" | "landing-zone" => "랜딩 존 (Landing Zone)".to_string(),
        "govern" | "governance" => "거버넌스 (Govern)".to_string(),
        "manage" => "운영 관리 (Manage)".to_string(),
        "secure" | "security" => "보안 (Security)".to_string(),
        "ready" => "준비 (Ready)".to_string(),
        "adopt" => "도입 (Adopt)".to_string(),
        "cost_optimization" | "cost-optimization" => "비용 최적화 (Cost Optimization)".to_string(),
        "operational_excellence" | "operational-excellence" => {
            "운영 우수성 (Operational Excellence)".to_string()
        }
        "performance_efficiency" | "performance-efficiency" => {
            "성능 효율성 (Performance Efficiency)".to_string()
        }
        "reliability" => "신뢰성 (Reliability)".to_string(),
        "high" => "높은 영향 (High Impact)".to_string(),
        "medium" => "보통 영향 (Medium Impact)".to_string(),
        "low" => "낮은 영향 (Low Impact)".to_string(),
        "" => "일반 기준".to_string(),
        other => other.to_string(),
    }
}

pub(super) const EMBEDDED_CSA_CASA_JSON: &str =
    include_str!("../../../../rule-catalog/framework-assessments/csa-assessments/casa.json");
pub(super) const EMBEDDED_CSA_ALZ_REVIEW_JSON: &str =
    include_str!("../../../../rule-catalog/framework-assessments/csa-assessments/alz-review.json");
pub(super) const EMBEDDED_CSA_GOLIVE_JSON: &str =
    include_str!("../../../../rule-catalog/framework-assessments/csa-assessments/golive.json");
pub(super) const EMBEDDED_CSA_MISSION_CRITICAL_JSON: &str = include_str!(
    "../../../../rule-catalog/framework-assessments/csa-assessments/mission-critical.json"
);
pub(super) const EMBEDDED_CSA_WAF_MATURITY_JSON: &str = include_str!(
    "../../../../rule-catalog/framework-assessments/csa-assessments/waf-maturity.json"
);
pub(super) const EMBEDDED_CSA_FINOPS_JSON: &str =
    include_str!("../../../../rule-catalog/framework-assessments/csa-assessments/finops.json");
