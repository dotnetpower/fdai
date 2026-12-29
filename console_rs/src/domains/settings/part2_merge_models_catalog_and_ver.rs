//! SRP submodule `part2_merge_models_catalog_and_ver` split from `settings`.

#[allow(unused_imports)]
use super::*;

pub(super) fn merge_models_catalog_and_verifiers(payload: &mut Value) {
    let Some(obj) = payload.as_object_mut() else {
        return;
    };
    let custom_deps = obj
        .get("custom_deployments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    // 1. Merge user-registered deployments into capabilities, narrator candidates, and T2 candidates.
    if !custom_deps.is_empty() {
        let caps = obj
            .entry("capabilities".to_string())
            .or_insert_with(|| json!([]));
        if let Some(arr) = caps.as_array_mut() {
            for dep in &custom_deps {
                let dep_id = dep
                    .get("deployment_id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let role = dep
                    .get("capability_role")
                    .and_then(Value::as_str)
                    .unwrap_or("t2.reasoner.verifier");
                let family = dep
                    .get("family")
                    .and_then(Value::as_str)
                    .or_else(|| dep.get("deployment_name").and_then(Value::as_str))
                    .unwrap_or("custom-model");
                let publisher = dep
                    .get("publisher")
                    .and_then(Value::as_str)
                    .unwrap_or("OpenAI");
                let tier = dep.get("tier").and_then(Value::as_str).unwrap_or("T2");
                let sku = dep
                    .get("sku")
                    .and_then(Value::as_str)
                    .unwrap_or("GlobalStandard");
                let tpm = dep
                    .get("capacity_tpm")
                    .and_then(Value::as_u64)
                    .unwrap_or(100_000);
                arr.push(json!({
                    "deployment_id": dep_id,
                    "name": role,
                    "family": family,
                    "deployment_name": dep.get("deployment_name").and_then(Value::as_str).unwrap_or(family),
                    "publisher": publisher,
                    "tier": tier,
                    "sku": sku,
                    "capacity_tpm": tpm,
                    "selection_mode": "console-registered",
                    "invocation": if tier == "T1" { "always" } else { "on_residual_ambiguity" },
                    "status": "registered",
                    "user_registered": true
                }));
            }
        }

        // Narrator T1 candidates
        let nar = obj
            .entry("narrator".to_string())
            .or_insert_with(|| json!({ "candidates": [] }));
        if let Some(nar_obj) = nar.as_object_mut() {
            let cands = nar_obj
                .entry("candidates".to_string())
                .or_insert_with(|| json!([]));
            if let Some(arr) = cands.as_array_mut() {
                for dep in &custom_deps {
                    let tier = dep.get("tier").and_then(Value::as_str).unwrap_or("");
                    let role = dep
                        .get("capability_role")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if tier == "T1" || role == "t1.narrator" {
                        let dname = dep
                            .get("deployment_name")
                            .and_then(Value::as_str)
                            .or_else(|| dep.get("family").and_then(Value::as_str))
                            .unwrap_or("");
                        if !dname.is_empty()
                            && !arr
                                .iter()
                                .any(|c| c.get("deployment").and_then(Value::as_str) == Some(dname))
                        {
                            arr.push(json!({
                                "deployment": dname,
                                "family": dep.get("family").cloned().unwrap_or(Value::Null),
                                "status": "registered"
                            }));
                        }
                    }
                }
            }
        }
    }

    // 2. Merge custom T2 deployments and distinct-publisher draft options into t2_model_policy.
    let policy = obj
        .entry("t2_model_policy".to_string())
        .or_insert_with(|| json!({ "primary_candidates": [], "secondary_candidates": [] }));
    if let Some(pol_obj) = policy.as_object_mut() {
        let mut add_t2 = |list_key: &str, publisher: &str, family: &str, status: &str| {
            let entry = pol_obj
                .entry(list_key.to_string())
                .or_insert_with(|| json!([]));
            if let Some(arr) = entry.as_array_mut() {
                let exists = arr.iter().any(|c| {
                    c.get("publisher")
                        .and_then(Value::as_str)
                        .is_some_and(|p| p.eq_ignore_ascii_case(publisher))
                        && c.get("family")
                            .and_then(Value::as_str)
                            .is_some_and(|f| f.eq_ignore_ascii_case(family))
                });
                if !exists {
                    arr.push(json!({
                        "publisher": publisher,
                        "family": family,
                        "catalog_status": status
                    }));
                }
            }
        };

        for dep in &custom_deps {
            let tier = dep.get("tier").and_then(Value::as_str).unwrap_or("");
            if tier == "T2" {
                let pub_name = dep
                    .get("publisher")
                    .and_then(Value::as_str)
                    .unwrap_or("OpenAI");
                let fam = dep
                    .get("family")
                    .and_then(Value::as_str)
                    .or_else(|| dep.get("deployment_name").and_then(Value::as_str))
                    .unwrap_or("");
                if !fam.is_empty() {
                    add_t2("primary_candidates", pub_name, fam, "registered");
                    add_t2("secondary_candidates", pub_name, fam, "registered");
                }
            }
        }

        // Options for a T2 change-request draft with distinct publishers. None of them is known to be
        // deployed or approved here, and the status says so.
        for (pub_name, fam) in [
            ("OpenAI", "gpt-5.4"),
            ("OpenAI", "o3"),
            ("Anthropic", "claude-sonnet-4.5"),
            ("Anthropic", "claude-opus-4.5"),
            ("Google", "gemini-2.5-pro"),
        ] {
            add_t2("primary_candidates", pub_name, fam, "not-deployed");
            add_t2("secondary_candidates", pub_name, fam, "not-deployed");
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelDeploymentCreateRequest {
    publisher: String,
    pub(super) family: String,
    pub(super) deployment_name: String,
    pub(super) tier: String,
    pub(super) capability_role: String,
    pub(super) sku: Option<String>,
    pub(super) capacity_tpm: Option<u64>,
}

pub(crate) fn contains_secret_pattern(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    low.contains("sk-")
        || low.contains("ghp_")
        || low.contains("akia")
        || low.contains("bearer ")
        || low.contains("api_key=")
        || low.contains("password=")
        || low.contains("secret=")
        || low.contains("-----begin ")
}

pub(super) async fn api_settings_models_deployment_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelDeploymentCreateRequest>,
) -> Response {
    if let Err((status, code)) =
        verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("models", status, code);
    }
    let publisher = req.publisher.trim();
    let Some(&canon_pub) = ALLOWED_MODEL_PUBLISHERS
        .iter()
        .find(|p| p.eq_ignore_ascii_case(publisher))
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_model_publisher",
                "message": "Select an allowed AI model provider (OpenAI, Anthropic, Google, xAI, Mistral, Azure-Foundry)."
            }),
        );
    };
    let family = req.family.trim();
    let dep_name = req.deployment_name.trim();
    if family.is_empty()
        || family.len() > MAX_ID_LEN
        || has_control_chars(family)
        || family.chars().any(char::is_whitespace)
        || contains_secret_pattern(family)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_model_family",
                "message": "Enter a valid model family identifier (no whitespace, control characters, or secrets)."
            }),
        );
    }
    if dep_name.is_empty()
        || dep_name.len() > MAX_ID_LEN
        || has_control_chars(dep_name)
        || dep_name.chars().any(char::is_whitespace)
        || !dep_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
        || contains_secret_pattern(dep_name)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_deployment_name",
                "message": "Deployment name allows only ASCII letters, digits, and ._:- characters."
            }),
        );
    }
    let tier = req.tier.trim();
    let Some(&canon_tier) = ALLOWED_MODEL_TIERS
        .iter()
        .find(|t| t.eq_ignore_ascii_case(tier))
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_model_tier",
                "message": "Model tier must be T1 or T2."
            }),
        );
    };
    let role = req.capability_role.trim();
    if !ALLOWED_MODEL_ROLES.contains(&role) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_capability_role",
                "message": "Select an allowed model capability_role."
            }),
        );
    }
    let sku = req
        .sku
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("GlobalStandard");
    if !ALLOWED_MODEL_SKUS.contains(&sku) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_model_sku",
                "message": "Select an allowed SKU (GlobalStandard, Standard, ProvisionedManaged, DataZoneStandard)."
            }),
        );
    }
    let tpm = req.capacity_tpm.unwrap_or(100_000);
    if !(1_000..=10_000_000).contains(&tpm) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_capacity_tpm",
                "message": "Tokens-per-minute (TPM) limit must be between 1,000 and 10,000,000."
            }),
        );
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dep_id = format!(
        "custom-{}-{}",
        sanitize_kv_segment(dep_name),
        now_ms % 1_000_000
    );
    let record = json!({
        "deployment_id": dep_id,
        "publisher": canon_pub,
        "family": family,
        "deployment_name": dep_name,
        "tier": canon_tier,
        "capability_role": role,
        "sku": sku,
        "capacity_tpm": tpm,
        "auth_mode": "managed_identity",
        "secrets_exposed": false,
        "execution_authority": false,
        "console_direct_activation_blocked": true
    });

    if state.db.settings_mutations_allowed() {
        let kv_key = format!(
            "settings:models:deployment:{}",
            sanitize_kv_segment(&dep_id)
        );
        let idem = extract_idempotency_key(&headers, "settings-models-deployment-create");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &record.to_string(),
                "console-v1-operator",
                "settings.models.deployment_create",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-models",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "execution_authority": false,
                        "db_receipt": receipt,
                        "deployment": record
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-models", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-models",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "execution_authority": false,
            "deployment": record
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelDeploymentDeleteRequest {
    pub(super) deployment_id: String,
    pub(super) confirmed: bool,
}

pub(super) async fn api_settings_models_deployment_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelDeploymentDeleteRequest>,
) -> Response {
    if let Err((status, code)) =
        verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("models", status, code);
    }
    let dep_id = req.deployment_id.trim();
    if dep_id.is_empty()
        || dep_id.len() > MAX_ID_LEN
        || has_control_chars(dep_id)
        || !dep_id.starts_with("custom-")
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_deployment_id",
                "message": "Only user-registered custom model deployments (custom-*) can be deleted."
            }),
        );
    }
    if !req.confirmed {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "delete_confirmation_required",
                "message": "Deleting a model deployment requires explicit confirmation (confirmed=true)."
            }),
        );
    }

    let tombstone = json!({
        "deployment_id": dep_id,
        "deleted": true,
        "execution_authority": false
    });
    if state.db.settings_mutations_allowed() {
        let kv_key = format!("settings:models:deployment:{}", sanitize_kv_segment(dep_id));
        let idem = extract_idempotency_key(&headers, "settings-models-deployment-delete");
        match state
            .db
            .execute_audited_kv_mutation(
                &kv_key,
                &tombstone.to_string(),
                "console-v1-operator",
                "settings.models.deployment_delete",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-models",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "deployment_id": dep_id,
                        "deleted": true,
                        "persisted": true,
                        "db_receipt": receipt
                    }),
                );
            }
            Err(error) => return settings_persistence_failure("settings-models", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-models",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "deployment_id": dep_id,
            "deleted": true,
            "persisted": false
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct ArmCatalogQuery {
    pub(super) auth_mode: Option<String>,
    pub(super) account: Option<String>,
    pub(super) subscription_id: Option<String>,
    pub(super) refresh: Option<String>,
}

const ARM_CATALOG_CACHE_TTL_SECS: u64 = 60;
const ARM_CATALOG_CACHE_MAX_ENTRIES: usize = 32;

type ArmCatalogCacheMap = std::collections::HashMap<String, (std::time::Instant, Value)>;

fn arm_catalog_cache() -> &'static tokio::sync::RwLock<ArmCatalogCacheMap> {
    static CACHE: std::sync::OnceLock<tokio::sync::RwLock<ArmCatalogCacheMap>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| tokio::sync::RwLock::new(std::collections::HashMap::new()))
}

pub(super) async fn api_settings_models_arm_catalog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ArmCatalogQuery>,
) -> Response {
    use fdai_http_runtime::model_provisioning::AzureAuthMode;
    use fdai_http_runtime::KeylessAzureAdapter;

    let mode = AzureAuthMode::parse(query.auth_mode.as_deref().unwrap_or("auto"));
    let delegated_bearer = headers
        .get("x-fdai-arm-bearer")
        .or_else(|| headers.get("authorization"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let force_refresh = query.refresh.as_deref().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    });
    let cache_key = format!(
        "{}|{}|{}",
        query.auth_mode.as_deref().unwrap_or("auto").trim(),
        query.subscription_id.as_deref().unwrap_or("").trim(),
        query.account.as_deref().unwrap_or("").trim(),
    );
    if !force_refresh && delegated_bearer.is_none() {
        let guard = arm_catalog_cache().read().await;
        if let Some((cached_at, payload)) = guard.get(&cache_key) {
            if cached_at.elapsed().as_secs() < ARM_CATALOG_CACHE_TTL_SECS {
                return settings_json_response(StatusCode::OK, payload.clone());
            }
        }
    }

    let adapter = match KeylessAzureAdapter::try_new(None) {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "adapter_init_failed", "message": e }),
            );
        }
    };

    let preflight = adapter.preflight_auth(mode, delegated_bearer).await;
    let sub_id = query
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| preflight.subscription_id.clone());

    let Some(sub_id) = sub_id else {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "azure-arm-live",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "not-measured",
                "preflight": preflight,
                "accounts": [],
                "selected_account": null,
                "catalog": [],
                "summary": { "t1_deployed": 0, "t1_provisionable": 0, "t2_deployed": 0, "t2_provisionable": 0, "partner_provisionable": 0 },
                "error": "subscription_unresolved",
                "message": "Could not resolve an active Azure subscription. Locally run `az login` and select signed-in user credentials, or in Azure select FDAI managed identity."
            }),
        );
    };

    let accounts = match adapter
        .discover_cognitive_accounts(&sub_id, mode, delegated_bearer)
        .await
    {
        Ok(a) => a,
        Err(err) => {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "azure-arm-live",
                    "domain": "settings",
                    "panel": "settings-models",
                    "measurement_status": "not-measured",
                    "preflight": preflight,
                    "subscription_id": sub_id,
                    "accounts": [],
                    "selected_account": null,
                    "catalog": [],
                    "summary": { "t1_deployed": 0, "t1_provisionable": 0, "t2_deployed": 0, "t2_provisionable": 0, "partner_provisionable": 0 },
                    "error": "arm_accounts_unavailable",
                    "message": err
                }),
            );
        }
    };

    let selected_account = query
        .account
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|wanted| {
            accounts
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(wanted) || a.id.eq_ignore_ascii_case(wanted))
                .cloned()
        })
        .or_else(|| accounts.first().cloned());

    let Some(account) = selected_account else {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "azure-arm-live",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "measured",
                "preflight": preflight,
                "subscription_id": sub_id,
                "accounts": [],
                "selected_account": null,
                "catalog": [],
                "summary": { "t1_deployed": 0, "t1_provisionable": 0, "t2_deployed": 0, "t2_provisionable": 0, "partner_provisionable": 0 },
                "message": "No Azure OpenAI or Azure AI Foundry (AIServices) account found in subscription."
            }),
        );
    };

    match adapter
        .discover_model_catalog(&sub_id, &account, mode, delegated_bearer)
        .await
    {
        Ok(catalog) => {
            let t1_deployed = catalog
                .iter()
                .filter(|m| m.tier == "T1" && m.deployed)
                .count();
            let t1_provisionable = catalog
                .iter()
                .filter(|m| m.tier == "T1" && m.provisionable)
                .count();
            let t2_deployed = catalog
                .iter()
                .filter(|m| m.tier == "T2" && m.deployed)
                .count();
            let t2_provisionable = catalog
                .iter()
                .filter(|m| m.tier == "T2" && m.provisionable)
                .count();
            let partner_provisionable = catalog
                .iter()
                .filter(|m| m.is_partner && m.provisionable)
                .count();
            let partner_account_mismatch = catalog
                .iter()
                .filter(|m| m.is_partner && m.status == "account-kind-mismatch")
                .count();
            let t1_probe_config =
                crate::repos::model_provision_executor::load_t1_probe_config(&state.db).await;
            let t1_routing =
                crate::repos::model_provision_executor::load_latest_t1_routing_snapshot(&state.db)
                    .await;
            let payload = json!({
                "source": "azure-arm-live",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "measured",
                "db_writes_allowed": state.db.settings_mutations_allowed(),
                "preflight": preflight,
                "subscription_id": sub_id,
                "accounts": accounts,
                "selected_account": account,
                "catalog": catalog,
                "t1_probe_config": t1_probe_config,
                "t1_routing": t1_routing,
                "summary": {
                    "t1_deployed": t1_deployed,
                    "t1_provisionable": t1_provisionable,
                    "t2_deployed": t2_deployed,
                    "t2_provisionable": t2_provisionable,
                    "partner_provisionable": partner_provisionable,
                    "partner_account_mismatch": partner_account_mismatch,
                    "total_catalog": catalog.len()
                }
            });
            if delegated_bearer.is_none() {
                let mut guard = arm_catalog_cache().write().await;
                if guard.len() >= ARM_CATALOG_CACHE_MAX_ENTRIES {
                    guard.retain(|_, (ts, _)| ts.elapsed().as_secs() < ARM_CATALOG_CACHE_TTL_SECS);
                }
                if guard.len() < ARM_CATALOG_CACHE_MAX_ENTRIES {
                    guard.insert(cache_key, (std::time::Instant::now(), payload.clone()));
                }
            }
            settings_json_response(StatusCode::OK, payload)
        }
        Err(err) => settings_json_response(
            StatusCode::OK,
            json!({
                "source": "azure-arm-live",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "not-measured",
                "preflight": preflight,
                "subscription_id": sub_id,
                "accounts": accounts,
                "selected_account": account,
                "catalog": [],
                "error": "arm_catalog_query_failed",
                "message": err
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelProvisionPlanRequest {
    pub(super) auth_mode: Option<String>,
    pub(super) subscription_id: Option<String>,
    pub(super) account: Option<String>,
    /// `"t1_all"` | `"t2_all"` | `"both"` | `"selected"`
    pub(super) tier_scope: String,
    pub(super) include_partners: Option<bool>,
    pub(super) selected_families: Option<Vec<String>>,
}

pub(super) async fn api_settings_models_provision_plan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelProvisionPlanRequest>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        return settings_json_response(
            status,
            json!({
                "error": code,
                "message": "Planning Azure model provisioning requires verified operator credentials",
                "execution_authority": false
            }),
        );
    }
    use fdai_http_runtime::model_provisioning::{build_batch_provision_plan, AzureAuthMode};
    use fdai_http_runtime::KeylessAzureAdapter;

    let scope = req.tier_scope.trim().to_ascii_lowercase();
    if !matches!(
        scope.as_str(),
        "t1" | "t1_all" | "t2" | "t2_all" | "both" | "all" | "selected"
    ) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_tier_scope",
                "message": "tier_scope must be one of: t1_all, t2_all, both, selected."
            }),
        );
    }
    let mode = AzureAuthMode::parse(req.auth_mode.as_deref().unwrap_or("auto"));
    let delegated_bearer = headers
        .get("x-fdai-arm-bearer")
        .or_else(|| headers.get("authorization"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let adapter = match KeylessAzureAdapter::try_new(None) {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "adapter_init_failed", "message": e }),
            );
        }
    };
    let preflight = adapter.preflight_auth(mode, delegated_bearer).await;
    let Some(sub_id) = req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| preflight.subscription_id.clone())
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "subscription_unresolved",
                "message": "No active Azure subscription resolved."
            }),
        );
    };
    let accounts = match adapter
        .discover_cognitive_accounts(&sub_id, mode, delegated_bearer)
        .await
    {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::BAD_GATEWAY,
                json!({ "error": "arm_accounts_failed", "message": e }),
            );
        }
    };
    let Some(account) = req
        .account
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|w| {
            accounts
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(w) || a.id.eq_ignore_ascii_case(w))
                .cloned()
        })
        .or_else(|| accounts.first().cloned())
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "no_cognitive_account", "message": "Target AI cognitive account not found." }),
        );
    };

    let catalog = match adapter
        .discover_model_catalog(&sub_id, &account, mode, delegated_bearer)
        .await
    {
        Ok(c) => c,
        Err(e) => {
            return settings_json_response(
                StatusCode::BAD_GATEWAY,
                json!({ "error": "arm_catalog_failed", "message": e }),
            );
        }
    };

    let include_partners = req.include_partners.unwrap_or(true);
    let effective_scope = if scope == "selected" {
        "both"
    } else {
        scope.as_str()
    };
    let specs = build_batch_provision_plan(
        &catalog,
        effective_scope,
        include_partners,
        req.selected_families.as_deref(),
    );
    let total_tpm: u64 = specs.iter().map(|s| s.capacity_tpm).sum();
    let t1_count = specs.iter().filter(|s| s.tier == "T1").count();
    let t2_count = specs.iter().filter(|s| s.tier == "T2").count();
    let partner_count = specs.iter().filter(|s| s.is_partner).count();

    let mut warnings: Vec<String> = Vec::new();
    if include_partners && !account.supports_partner_models {
        warnings.push(format!(
            "선택한 계정('{}', {})은 OpenAI 전용 계정입니다. Anthropic·Mistral·Cohere 등 파트너 모델을 함께 생성하려면 Azure AI Foundry(AIServices) 계정을 선택하세요.",
            account.name, account.kind
        ));
    }
    if specs.is_empty() {
        warnings.push(String::from(
            "현재 리전·계정에서 추가 프로비저닝 가능한 모델(할당량 보유 & 미배포)이 없습니다.",
        ));
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "azure-arm-dry-run",
            "domain": "settings",
            "panel": "settings-models",
            "execution_authority": false,
            "auth_mode": mode.as_str(),
            "subscription_id": sub_id,
            "account": account,
            "tier_scope": scope,
            "include_partners": include_partners,
            "specs": specs,
            "summary": {
                "total_count": specs.len(),
                "t1_count": t1_count,
                "t2_count": t2_count,
                "partner_count": partner_count,
                "total_capacity_tpm": total_tpm
            },
            "warnings": warnings
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelProvisionApplyRequest {
    pub(super) auth_mode: Option<String>,
    pub(super) subscription_id: Option<String>,
    pub(super) account: Option<String>,
    pub(super) tier_scope: Option<String>,
    pub(super) include_partners: Option<bool>,
    pub(super) selected_families: Option<Vec<String>>,
    pub(super) specs: Option<Vec<fdai_http_runtime::model_provisioning::ArmDeploymentSpec>>,
    pub(super) confirmed: Option<bool>,
}

pub(super) async fn api_settings_models_provision_apply(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelProvisionApplyRequest>,
) -> Response {
    let approver = match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
        Ok(actor) => actor,
        Err((status, code)) => {
            return settings_json_response(
                status,
                json!({
                    "error": code,
                    "message": "Applying live Azure model provisioning requires verified Owner credentials",
                    "execution_authority": false
                }),
            );
        }
    };
    // The shared token identifies a service, and the name that comes with it is only a claim.
    if headers.contains_key(crate::mutation_auth::HEADER_OPERATOR_TOKEN) {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "signed_in_person_required",
                "message": "A signed-in Owner must approve a model deployment in Azure.",
                "execution_authority": false
            }),
        );
    }
    use fdai_http_runtime::model_provisioning::{build_batch_provision_plan, AzureAuthMode};
    use fdai_http_runtime::KeylessAzureAdapter;

    if req.confirmed != Some(true) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "confirmation_required",
                "message": "Creating a live Azure model deployment requires explicit confirmation (confirmed=true)."
            }),
        );
    }

    let mode = AzureAuthMode::parse(req.auth_mode.as_deref().unwrap_or("auto"));
    let delegated_bearer = headers
        .get("x-fdai-arm-bearer")
        .or_else(|| headers.get("authorization"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let adapter = match KeylessAzureAdapter::try_new(None) {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "error": "adapter_init_failed", "message": e }),
            );
        }
    };
    let preflight = adapter
        .preflight_auth(mode, delegated_bearer.as_deref())
        .await;
    if !preflight.management_token_ok {
        return settings_json_response(
            StatusCode::UNAUTHORIZED,
            json!({
                "error": "arm_auth_unavailable",
                "message": preflight.detail
            }),
        );
    }

    let Some(sub_id) = req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| preflight.subscription_id.clone())
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            crate::i18n::localized_error_value(
                "subscription_unresolved",
                "No active Azure subscription resolved.",
            ),
        );
    };

    let accounts = match adapter
        .discover_cognitive_accounts(&sub_id, mode, delegated_bearer.as_deref())
        .await
    {
        Ok(a) => a,
        Err(e) => {
            return settings_json_response(
                StatusCode::BAD_GATEWAY,
                json!({ "error": "arm_accounts_failed", "message": e }),
            );
        }
    };
    let Some(account) = req
        .account
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|w| {
            accounts
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(w) || a.id.eq_ignore_ascii_case(w))
                .cloned()
        })
        .or_else(|| accounts.first().cloned())
    else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "no_cognitive_account", "message": "Target AI cognitive account not found." }),
        );
    };

    let specs = if let Some(explicit) = req.specs.filter(|v| !v.is_empty()) {
        explicit
    } else {
        let catalog = match adapter
            .discover_model_catalog(&sub_id, &account, mode, delegated_bearer.as_deref())
            .await
        {
            Ok(c) => c,
            Err(e) => {
                return settings_json_response(
                    StatusCode::BAD_GATEWAY,
                    json!({ "error": "arm_catalog_failed", "message": e }),
                );
            }
        };
        let scope = req.tier_scope.as_deref().unwrap_or("t1_all");
        let include_partners = req.include_partners.unwrap_or(true);
        build_batch_provision_plan(
            &catalog,
            scope,
            include_partners,
            req.selected_families.as_deref(),
        )
    };

    match crate::repos::model_provision_executor::start_governed_provision_job(
        state.model_provision_jobs.clone(),
        state.workspace_root.clone(),
        state.db.clone(),
        sub_id,
        account,
        specs,
        mode,
        delegated_bearer,
        approver,
    )
    .await
    {
        Ok(job) => settings_json_response(
            StatusCode::ACCEPTED,
            json!({
                "source": "fdai-model-provision-executor",
                "domain": "settings",
                "panel": "settings-models",
                "accepted": true,
                "job": job
            }),
        ),
        Err(err) => settings_json_response(
            StatusCode::CONFLICT,
            json!({ "error": "provision_start_rejected", "message": err }),
        ),
    }
}

pub(super) async fn api_settings_models_provision_jobs(State(state): State<AppState>) -> Response {
    let jobs = state.model_provision_jobs.list_all();
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "fdai-model-provision-executor",
            "domain": "settings",
            "panel": "settings-models",
            "jobs": jobs
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelProvisionCancelRequest {
    pub(super) job_id: String,
}

pub(super) async fn api_settings_models_provision_cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelProvisionCancelRequest>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        return settings_json_response(
            status,
            json!({
                "error": code,
                "message": "Cancelling Azure model provisioning jobs requires verified operator credentials",
                "cancelled": false,
                "execution_authority": false
            }),
        );
    }
    let ok = state.model_provision_jobs.cancel(req.job_id.trim());
    settings_json_response(
        if ok {
            StatusCode::OK
        } else {
            StatusCode::NOT_FOUND
        },
        json!({
            "cancelled": ok,
            "job_id": req.job_id.trim()
        }),
    )
}

/// Deployment that answers T1 calls in this process: the same resolution the chat uses. The probe's
/// own pick only takes effect once the resolved-models manifest carries it.
fn bound_t1_deployment() -> Option<String> {
    fdai_adapter_cloud::AzureOpenAiConfig::from_env().map(|cfg| cfg.deployment)
}

pub(super) async fn api_settings_models_t1_probe_get(State(state): State<AppState>) -> Response {
    let config = crate::repos::model_provision_executor::load_t1_probe_config(&state.db).await;
    let snapshot = crate::repos::model_provision_executor::recompute_t1_routing_snapshot(
        &state.workspace_root,
        &state.db,
        &config,
        false,
        false,
    )
    .await;
    let transitions =
        crate::repos::model_provision_executor::load_recent_routing_transitions(&state.db).await;
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "core-t1-mini-routing",
            "domain": "settings",
            "panel": "settings-models",
            "execution_authority": false,
            "config": config,
            "candidate_count": snapshot.candidates.len(),
            "bound_deployment": bound_t1_deployment(),
            "routing": snapshot,
            "transitions": transitions
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct T1ProbeConfigPatchRequest {
    pub(super) enabled: Option<bool>,
    pub(super) interval_seconds: Option<u64>,
    pub(super) auth_mode: Option<String>,
    pub(super) max_total_p50_ms: Option<u64>,
    pub(super) priority_order: Option<Vec<String>>,
}

pub(super) async fn api_settings_models_t1_probe_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<T1ProbeConfigPatchRequest>,
) -> Response {
    if let Err((status, code)) =
        verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("models", status, code);
    }
    use fdai_http_runtime::model_provisioning::AzureAuthMode;
    use fdai_http_runtime::model_routing_policy::{
        MAX_T1_MAX_TOTAL_P50_MS, MIN_T1_MAX_TOTAL_P50_MS,
    };
    let mut cfg = crate::repos::model_provision_executor::load_t1_probe_config(&state.db).await;
    if let Some(en) = req.enabled {
        cfg.enabled = en;
    }
    if let Some(iv) = req.interval_seconds {
        if !(30..=3600).contains(&iv) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_probe_interval",
                    "message": "Latency probe interval must be between 30 and 3600 seconds."
                }),
            );
        }
        cfg.interval_seconds = iv;
    }
    if let Some(ref am) = req.auth_mode {
        cfg.auth_mode = AzureAuthMode::parse(am).as_str().to_string();
    }
    let policy_changed = req.max_total_p50_ms.is_some() || req.priority_order.is_some();
    if let Some(ms) = req.max_total_p50_ms {
        if !(MIN_T1_MAX_TOTAL_P50_MS..=MAX_T1_MAX_TOTAL_P50_MS).contains(&ms) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_latency_threshold",
                    "message": "Auto-switch latency threshold must be between 1000 and 15000 ms."
                }),
            );
        }
        cfg.max_total_p50_ms = ms;
    }
    if let Some(order) = req.priority_order {
        let mut seen = std::collections::BTreeSet::new();
        cfg.priority_order = order
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && seen.insert(s.to_ascii_lowercase()))
            .take(32)
            .collect();
    }
    cfg.updated_at_epoch_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let persisted = crate::repos::model_provision_executor::save_t1_probe_config(&state.db, &cfg)
        .await
        .unwrap_or(false);
    let routing = crate::repos::model_provision_executor::recompute_t1_routing_snapshot(
        &state.workspace_root,
        &state.db,
        &cfg,
        persisted,
        policy_changed,
    )
    .await;
    let transitions =
        crate::repos::model_provision_executor::load_recent_routing_transitions(&state.db).await;
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "core-t1-mini-routing",
            "domain": "settings",
            "panel": "settings-models",
            "persisted": persisted,
            "config": cfg,
            "routing": routing,
            "transitions": transitions
        }),
    )
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct T1ProbeRunRequest {
    pub(super) auth_mode: Option<String>,
}

pub(super) async fn api_settings_models_t1_probe_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Option<Json<T1ProbeRunRequest>>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        return settings_json_response(
            status,
            json!({
                "error": code,
                "message": "Running a live T1 model probe cycle requires verified operator credentials",
                "execution_authority": false
            }),
        );
    }
    use fdai_http_runtime::model_provisioning::AzureAuthMode;
    let mode = body
        .and_then(|Json(r)| r.auth_mode)
        .map(|m| AzureAuthMode::parse(&m));
    match crate::repos::model_provision_executor::run_t1_probe_cycle_once(
        &state.workspace_root,
        &state.db,
        mode,
    )
    .await
    {
        Ok(snap) => settings_json_response(
            StatusCode::OK,
            json!({
                "source": "core-t1-mini-routing",
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "measured",
                "routing": snap
            }),
        ),
        Err(err) => settings_json_response(
            StatusCode::BAD_GATEWAY,
            json!({ "error": "t1_probe_failed", "message": err }),
        ),
    }
}

pub(super) async fn api_settings_runtime_get(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    // Only an Owner may change the operating policy. The screen locks its controls for everyone else.
    let can_manage = crate::access_gate::private_data_viewer(&state, &headers).await.is_owner_role();
    let up = state.upstream.get_json("/runtime/settings", auth).await;
    let locked_invariants = json!({
        "shadow_default_locked": true,
        "no_zero_for_unmeasured_locked": true,
        "silence_means_deny_locked": true,
        "seven_safeguards_required": true
    });
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut db_enriched = false;
            if state.db.is_configured() {
                if let Some(db_data) = repos::settings::fetch_settings_runtime(&state.db).await {
                    db_enriched = enrich_json_value(&mut payload, &db_data);
                    if db_data
                        .get("has_persisted_runtime_settings")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        if let (Some(p_obj), Some(d_obj)) =
                            (payload.as_object_mut(), db_data.as_object())
                        {
                            for key in [
                                "revision",
                                "autonomy_profile",
                                "approval_expiry_min",
                                "turn_budget_sec",
                                "batch_concurrency",
                                "cost_alert_min",
                                "availability_policy",
                                "own_restart_approval",
                                "has_persisted_runtime_settings",
                                "updated_at",
                            ] {
                                if let Some(v) = d_obj.get(key) {
                                    if !v.is_null() {
                                        p_obj.insert(key.to_string(), v.clone());
                                        db_enriched = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let mut resp = json!({
                "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
                "domain": "settings",
                "panel": "settings-runtime",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "locked_invariants": locked_invariants,
                "can_manage": can_manage,
                "data": payload
            });
            if state.db.is_configured() {
                if let Some(obj) = resp.as_object_mut() {
                    obj.insert(
                        "db_writes_allowed".to_string(),
                        json!(state.db.settings_mutations_allowed()),
                    );
                }
            }
            return settings_json_response(StatusCode::OK, resp);
        }
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_runtime(&state.db).await {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-runtime",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "locked_invariants": locked_invariants,
                    "can_manage": can_manage,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/runtime/settings",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-runtime"));
        obj.insert("locked_invariants".to_string(), locked_invariants);
        obj.insert("can_manage".to_string(), json!(can_manage));
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
pub(super) struct RuntimePatchRequest {
    pub(super) revision: Option<u64>,
    pub(super) autonomy_profile: Option<String>,
    pub(super) approval_expiry_min: Option<u64>,
    pub(super) turn_budget_sec: Option<u64>,
    pub(super) batch_concurrency: Option<u64>,
    pub(super) cost_alert_min: Option<u64>,
    pub(super) availability_policy: Option<Value>,
    pub(super) own_restart_approval: Option<bool>,
    pub(super) risk_acknowledged: Option<bool>,
    pub(super) shadow_default: Option<bool>,
    pub(super) no_zero_for_unmeasured: Option<bool>,
    pub(super) silence_means_deny: Option<bool>,
}

pub(super) async fn api_settings_runtime_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<RuntimePatchRequest>,
) -> Response {
    let owner = crate::mutation_auth::MutationAuthPolicy {
        // The audit log names the owner who lets people approve their own restarts.
        require_signed_in_person: req.own_restart_approval.is_some(),
        ..crate::mutation_auth::MutationAuthPolicy::owner_write()
    };
    let person = crate::mutation_auth::verify_mutation_actor(&headers, state.db.is_configured(), owner);
    let person = match person.await {
        Ok(person) => person,
        Err((status, code)) => return settings_auth_error_response("runtime", status, code),
    };
    let actor = person.id;
    // Constitutional invariants cannot be disabled.
    if req.shadow_default == Some(false)
        || req.no_zero_for_unmeasured == Some(false)
        || req.silence_means_deny == Some(false)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invariant_violation",
                "message": "Locked constitutional invariants (shadow_default, no_zero_for_unmeasured, silence_means_deny) cannot be disabled"
            }),
        );
    }

    if let Some(ref profile) = req.autonomy_profile {
        if !ALLOWED_AUTONOMY_PROFILES.contains(&profile.as_str()) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_autonomy_profile",
                    "message": "Unsupported autonomy_profile value"
                }),
            );
        }
    }

    if let Some(expiry) = req.approval_expiry_min {
        if !(60..=4320).contains(&expiry) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_approval_expiry_min",
                    "message": "approval_expiry_min must be within 60..=4320"
                }),
            );
        }
    }

    if let Some(budget) = req.turn_budget_sec {
        if !(10..=300).contains(&budget) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_turn_budget_sec",
                    "message": "turn_budget_sec must be within 10..=300"
                }),
            );
        }
    }

    if let Some(conc) = req.batch_concurrency {
        if !(1..=4).contains(&conc) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_batch_concurrency",
                    "message": "batch_concurrency must be within 1..=4"
                }),
            );
        }
    }

    if req.cost_alert_min.is_some_and(|amount| amount > fdai_agents::promotion::COST_ALERT_MIN_LIMIT) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_cost_alert_min",
                "message": "cost_alert_min must be within 0..=100000000"
            }),
        );
    }

    if let Some(ref policy) = req.availability_policy {
        // Any other key would be saved without an effect.
        let only_enabled = policy
            .as_object()
            .is_some_and(|p| p.len() == 1 && p.get("enabled").is_some_and(Value::is_boolean));
        if !only_enabled {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_availability_policy",
                    "message": "availability_policy accepts only {\"enabled\": true} or {\"enabled\": false}"
                }),
            );
        }
    }

    let mut changes = Map::new();
    if let Some(profile) = &req.autonomy_profile {
        changes.insert("autonomy_profile".to_string(), json!(profile));
    }
    if let Some(expiry) = req.approval_expiry_min {
        changes.insert("approval_expiry_min".to_string(), json!(expiry));
    }
    if let Some(budget) = req.turn_budget_sec {
        changes.insert("turn_budget_sec".to_string(), json!(budget));
    }
    if let Some(conc) = req.batch_concurrency {
        changes.insert("batch_concurrency".to_string(), json!(conc));
    }
    if let Some(amount) = req.cost_alert_min {
        changes.insert("cost_alert_min".to_string(), json!(amount));
    }
    if let Some(policy) = &req.availability_policy {
        changes.insert("availability_policy".to_string(), policy.clone());
    }
    if let Some(enabled) = req.own_restart_approval {
        // The audit log names who chose this and when.
        let chosen = json!({"enabled": enabled, "by": actor, "by_name": person.name, "at_ms": super::part13_self_observation::now_ms()});
        changes.insert(fdai_agents::promotion::OWN_RESTART_APPROVAL.to_string(), chosen);
    }

    if changes.is_empty() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_runtime_patch",
                "message": "At least one adjustable runtime policy field must be provided"
            }),
        );
    }

    let high_impact_profile = req
        .autonomy_profile
        .as_deref()
        .is_some_and(|p| p != "multi-operator-shadow" && p != "standard-shadow");
    let high_impact_expiry = req.approval_expiry_min.is_some_and(|m| m != 4320);
    let hides_outages =
        req.availability_policy.as_ref().is_some_and(|p| p.get("enabled") == Some(&Value::Bool(false)));
    let high_impact = high_impact_profile
        || high_impact_expiry
        || hides_outages
        || req.own_restart_approval == Some(true);

    if high_impact && req.risk_acknowledged != Some(true) {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "risk_acknowledgement_required",
                "message": "High-impact runtime policy changes require explicit risk_acknowledged=true confirmation"
            }),
        );
    }

    // Keep the values that this request does not name. Losing the read-only profile here would allow
    // changes again.
    if state.db.is_configured() {
        match repos::settings::fetch_kv_exact(&state.db, "settings:runtime:v1").await {
            Ok(Some((saved, _))) => {
                for (key, value) in saved.get("changes").and_then(Value::as_object).into_iter().flatten() {
                    changes.entry(key.clone()).or_insert_with(|| value.clone());
                }
            }
            Ok(None) => {}
            Err(_) => {
                return settings_persistence_failure("settings-runtime", "saved_policy_unavailable");
            }
        }
    }
    let saved_policy = json!({
        "revision": req.revision,
        "changes": changes,
        "risk_acknowledged": req.risk_acknowledged.unwrap_or(false)
    });

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-runtime-patch");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:runtime:v1",
                &saved_policy.to_string(),
                &actor,
                "settings.runtime.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                let _ = state.db.reload_saved_settings().await;
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-runtime",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "high_impact": high_impact,
                        "seven_safeguards_required": true,
                        "persisted": true,
                        "persisted_upstream": false,
                        "db_receipt": receipt,
                        "data": saved_policy
                    }),
                );
            }
            Err(err_code) => {
                return settings_persistence_failure("settings-runtime", &err_code);
            }
        }
    }

    let status_label = if state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v1-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-runtime",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "validated": true,
            "high_impact": high_impact,
            "seven_safeguards_required": true,
            "persisted": false,
            "persisted_upstream": false,
            "reason": if state.db.is_configured() {
                "db_writes_disabled_readonly_mode"
            } else {
                "database_not_configured"
            },
            "normalized": saved_policy
        }),
    )
}

pub(super) fn build_azure_iam_groups_payload(saved_profile: Option<Value>) -> Value {
    let digest = fdai_contracts::azure_iam_groups::azure_iam_catalog_digest_hex(
        fdai_contracts::azure_iam_groups::EMBEDDED_AZURE_IAM_CATALOG_JSON,
    );
    match fdai_contracts::azure_iam_groups::load_embedded_azure_iam_catalog() {
        Ok(catalog) => {
            let valid = fdai_domain_core::azure_iam_catalog::validate_azure_iam_catalog(&catalog);
            let default_selection = json!({
                "workload_group": catalog.defaults.default_workload_group,
                "binding_mode": catalog.defaults.binding_mode,
                "custom_role_scope": catalog.defaults.custom_role_scope,
                "dev_gateway_executor_group": catalog.defaults.dev_gateway_executor_group,
                "environment": "dev",
                "pim_required": catalog.defaults.pim_required
            });
            let active_selection = saved_profile.unwrap_or(default_selection);
            let tfvars_preview = render_azure_iam_tfvars_preview(&active_selection);
            json!({
                "catalog_id": catalog.catalog_id,
                "schema_version": catalog.schema_version,
                "catalog_digest": digest,
                "catalog_valid": valid.is_ok(),
                "defaults": catalog.defaults,
                "safety_floor": catalog.safety_floor,
                "groups": catalog.groups,
                "no_target_azure_role_agents": catalog.no_target_azure_role_agents,
                "human_admin_groups": catalog.human_admin_groups,
                "active_selection": active_selection,
                "tfvars_preview": tfvars_preview,
                "direct_infra_mutation_blocked": true,
                "execution_authority": false
            })
        }
        Err(err) => json!({
            "catalog_valid": false,
            "error": err,
            "direct_infra_mutation_blocked": true,
            "execution_authority": false
        }),
    }
}

pub(super) fn render_azure_iam_tfvars_preview(sel: &Value) -> String {
    let binding_mode = sel
        .get("binding_mode")
        .and_then(Value::as_str)
        .unwrap_or("direct");
    let custom_role_scope = sel
        .get("custom_role_scope")
        .and_then(Value::as_str)
        .unwrap_or("subscription");
    let devgw_group = sel
        .get("dev_gateway_executor_group")
        .and_then(Value::as_str)
        .unwrap_or("operator");
    let workload_group = sel
        .get("workload_group")
        .and_then(Value::as_str)
        .unwrap_or("reader");
    let scope_line = if custom_role_scope == "management_group" {
        "fdai_iam_role_definition_scope = \"/providers/Microsoft.Management/managementGroups/<mg-id>\"\n"
    } else {
        "# fdai_iam_role_definition_scope omitted -> defaults to current subscription\n"
    };
    format!(
        "enable_fdai_iam_permission_groups = true\n\
         # selected workload tier: {workload_group} (PIM not required)\n\
         fdai_iam_binding_mode = \"{binding_mode}\"\n\
         dev_gateway_executor_iam_group = \"{devgw_group}\"\n\
         {scope_line}"
    )
}

pub(super) async fn api_settings_telemetry_governance_get(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let policy = fdai_domain_core::telemetry_governance::load_embedded_telemetry_privacy_policy();
    let explicit_auth = extract_auth(&headers);
    let has_auth = if explicit_auth.is_some() {
        true
    } else if state.db.is_configured() {
        verify_settings_mutation_auth(&headers, true, false)
            .await
            .is_ok()
    } else {
        true
    };
    if state.db.is_configured() && !has_auth {
        return settings_json_response(
            StatusCode::UNAUTHORIZED,
            json!({
                "error": "authentication_required",
                "direct_infra_mutation_blocked": true,
                "execution_authority": false
            }),
        );
    }

    let mut active_denials: Vec<Value> = Vec::new();
    let mut enrolled_oss: Vec<Value> = Vec::new();
    let mut recipe_candidates: Vec<Value> = Vec::new();
    let mut diagnostic_bindings_total: i64 = 0;
    let mut cached_tables_total: i64 = 0;
    let mut receipts_24h_total: i64 = 0;

    if state.db.is_configured() {
        let tenant_id = std::env::var("AZURE_TENANT_ID")
            .unwrap_or_default()
            .trim()
            .to_string();
        let tenant_lit = fdai_http_runtime::pg_adapter::pg_quote_literal(&tenant_id);
        let denials_sql = format!(
            "SELECT permission_fingerprint, scope_arm_id, target_backend, disposition, \
                    COALESCE(downgraded_mode, ''), decided_by, reason \
             FROM telemetry_permission_decision_ledger \
             WHERE LOWER(tenant_id) = LOWER({tenant_lit}) \
               AND disposition IN ('deny_permanent','deny_until_ttl','deny_with_downgrade','deny_once') \
             ORDER BY updated_at DESC LIMIT 50"
        );
        let oss_sql = format!(
            "SELECT backend_id, backend_kind, pinned_origin, display_name, default_privacy_level \
             FROM telemetry_enrolled_oss_backend \
             WHERE LOWER(tenant_id) = LOWER({tenant_lit}) AND active = TRUE \
             ORDER BY enrolled_at DESC LIMIT 32"
        );
        let cand_sql = format!(
            "SELECT candidate_id, workspace_id, table_name, autonomy_mode, privacy_level, backtest_samples \
             FROM telemetry_recipe_candidate \
             WHERE LOWER(tenant_id) = LOWER({tenant_lit}) \
             ORDER BY updated_at DESC LIMIT 32"
        );
        let counts_sql = format!(
            "SELECT \
               (SELECT COUNT(*) FROM telemetry_diagnostic_binding), \
               (SELECT COUNT(*) FROM telemetry_workspace_schema_cache WHERE expires_at > NOW()), \
               (SELECT COUNT(*) FROM telemetry_query_receipt WHERE LOWER(tenant_id) = LOWER({tenant_lit}) AND recorded_at >= NOW() - INTERVAL '24 hours')"
        );
        let (d_res, o_res, c_res, cnt_res) = tokio::join!(
            state.db.query_single_readonly(&denials_sql),
            state.db.query_single_readonly(&oss_sql),
            state.db.query_single_readonly(&cand_sql),
            state.db.query_single_readonly(&counts_sql),
        );
        if let Ok(tbl) = d_res {
            for row in &tbl.rows {
                let g = |i: usize| {
                    row.get(i)
                        .and_then(|v| v.as_deref())
                        .unwrap_or("")
                        .to_string()
                };
                let safe_reason =
                    fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(&g(6))
                        .sanitized;
                active_denials.push(json!({
                    "permission_fingerprint": g(0),
                    "scope_arm_id": g(1),
                    "target_backend": g(2),
                    "disposition": g(3),
                    "downgraded_mode": g(4),
                    "decided_by": g(5),
                    "reason": safe_reason,
                }));
            }
        }
        if let Ok(tbl) = o_res {
            for row in &tbl.rows {
                let g = |i: usize| {
                    row.get(i)
                        .and_then(|v| v.as_deref())
                        .unwrap_or("")
                        .to_string()
                };
                enrolled_oss.push(json!({
                    "backend_id": g(0),
                    "backend_kind": g(1),
                    "pinned_origin": g(2),
                    "display_name": g(3),
                    "default_privacy_level": g(4),
                }));
            }
        }
        if let Ok(tbl) = c_res {
            for row in &tbl.rows {
                let g = |i: usize| {
                    row.get(i)
                        .and_then(|v| v.as_deref())
                        .unwrap_or("")
                        .to_string()
                };
                recipe_candidates.push(json!({
                    "candidate_id": g(0),
                    "workspace_id": g(1),
                    "table_name": g(2),
                    "autonomy_mode": g(3),
                    "privacy_level": g(4),
                    "backtest_samples": g(5).parse::<u32>().unwrap_or(0),
                }));
            }
        }
        if let Ok(tbl) = cnt_res {
            if let Some(row) = tbl.rows.first() {
                diagnostic_bindings_total = row
                    .first()
                    .and_then(|v| v.as_deref())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                cached_tables_total = row
                    .get(1)
                    .and_then(|v| v.as_deref())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                receipts_24h_total = row
                    .get(2)
                    .and_then(|v| v.as_deref())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            }
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "embedded-policy-and-live-db",
            "domain": "settings",
            "panel": "settings-iam",
            "direct_infra_mutation_blocked": true,
            "execution_authority": false,
            "privacy_policy": {
                "policy_id": policy.policy_id,
                "policy_revision": policy.policy_revision,
                "default_unknown_source_level": "L3",
                "denied_tables": policy.denied_tables.iter().collect::<Vec<_>>(),
                "l1_approved_tables": policy.l1_approved_table_columns.keys().collect::<Vec<_>>(),
                "l2_approved_dimensions": policy.l2_approved_dimensions.iter().collect::<Vec<_>>(),
            },
            "coverage": {
                "diagnostic_bindings_total": diagnostic_bindings_total,
                "cached_schema_tables_total": cached_tables_total,
                "receipts_24h_total": receipts_24h_total,
            },
            "active_permission_denials": active_denials,
            "enrolled_oss_backends": enrolled_oss,
            "recipe_candidates": recipe_candidates,
        }),
    )
}
