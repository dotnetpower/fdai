// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Lets an owner change the registered environment variables of the services in the console.
//!
//! Plain values become one `state_kv` row each. A secret goes to the secret store, and its row records
//! only that it was saved. No response contains a secret.

use super::*;
use fdai_contracts::runtime_settings::{
    self, ApplyMode, LockReason, SettingClass, SettingSpec, SETTING_KEY_PREFIX,
};
use fdai_http_runtime::runtime_settings_store::{self, SecretStore};
use std::collections::BTreeMap;

const PANEL: &str = "settings-environment";
const MAX_SHOWN_VALUE_CHARS: usize = 400;

type SavedRow = (Value, String);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EnvironmentSettingPatch {
    pub(super) name: String,
    /// `null` removes the saved value, so the deployment value applies again.
    pub(super) value: Option<String>,
}

fn message(code: &str) -> (&'static str, &'static str) {
    match code {
        "secret_store_not_configured" => (
            "이 배포에는 비밀값 저장소가 연결되어 있지 않아 저장하지 않았습니다. 배포 설정에서 Key Vault를 연결하세요.",
            "Not saved, because this deployment has no secret store. Connect Key Vault in the deployment settings.",
        ),
        "secret_mount_not_configured" => (
            "서비스가 비밀값을 읽을 경로가 없어 저장하지 않았습니다. 배포 설정에서 비밀값 경로를 연결하세요.",
            "Not saved, because the services have no path to read secrets from. Connect the secret path in the deployment settings.",
        ),
        "key_vault_address_invalid" => (
            "설정된 Key Vault 주소가 올바르지 않습니다.",
            "The configured Key Vault address is not valid.",
        ),
        "key_vault_sign_in_failed" | "azure_adapter_unavailable" => (
            "Azure 로그인에 실패해 저장하지 않았습니다.",
            "Not saved, because the Azure sign-in failed.",
        ),
        "key_vault_access_denied" => (
            "콘솔에 Key Vault 쓰기 권한이 없어 저장하지 않았습니다.",
            "Not saved, because the console has no write access to Key Vault.",
        ),
        "secret_bundle_invalid" => (
            "Key Vault에 있는 설정 비밀값 묶음(fdai-settings-secrets)을 읽을 수 없어, 덮어쓰지 않고 멈췄습니다.",
            "Not saved, because the settings secrets in Key Vault (fdai-settings-secrets) cannot be read. Nothing was overwritten.",
        ),
        "secret_bundle_full" => (
            "설정 비밀값의 전체 크기가 Key Vault 한도를 넘어 저장하지 않았습니다.",
            "Not saved, because all settings secrets together exceed the Key Vault size limit.",
        ),
        "secret_bundle_busy" => (
            "다른 사람이 같은 때에 비밀값을 바꾸고 있어 저장하지 못했습니다. 잠시 뒤 다시 시도하세요.",
            "Not saved, because another change ran at the same time. Try again in a moment.",
        ),
        "secret_file_write_failed" => (
            "비밀값 파일을 쓰지 못했습니다. 폴더 권한을 확인하세요.",
            "The secret file could not be written. Check the folder permissions.",
        ),
        "unknown_setting" => (
            "이 화면에서 바꿀 수 없는 항목입니다.",
            "This item cannot be changed here.",
        ),
        "locked_by_deployment" => (
            "배포 설정이 이 항목을 고정했습니다.",
            "The deployment locks this item.",
        ),
        "settings_writes_disabled" => (
            "이 콘솔은 설정을 저장할 수 없습니다. 데이터베이스 연결과 쓰기 허용을 확인하세요.",
            "This console cannot save settings. Check the database connection and its write permission.",
        ),
        _ => (
            "비밀값 저장소가 응답하지 않아 저장하지 않았습니다. 잠시 후 다시 시도하세요.",
            "Not saved, because the secret store did not respond. Try again later.",
        ),
    }
}

fn refusal(status: StatusCode, code: &str) -> Response {
    let (ko, en) = message(code);
    refusal_with(status, code, ko, en)
}

fn refusal_with(status: StatusCode, code: &str, ko: &str, en: &str) -> Response {
    settings_json_response(
        status,
        json!({
            "error": code,
            "message_ko": ko,
            "message_en": en,
            "domain": "settings",
            "panel": PANEL,
            "persisted": false
        }),
    )
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.trim().is_empty())
}

fn shorten(value: &str) -> String {
    if value.chars().count() <= MAX_SHOWN_VALUE_CHARS {
        return value.to_string();
    }
    let head: String = value.chars().take(MAX_SHOWN_VALUE_CHARS).collect();
    format!("{head}…")
}

async fn saved_rows(state: &AppState) -> Result<BTreeMap<String, SavedRow>, String> {
    let sql = format!(
        "SELECT key, value::text, \
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv WHERE starts_with(key, '{SETTING_KEY_PREFIX}')"
    );
    let result = state.db.query_single_readonly(&sql).await?;
    Ok(result
        .rows
        .into_iter()
        .filter_map(|row| {
            let mut cells = row.into_iter();
            let name = cells.next()??.strip_prefix(SETTING_KEY_PREFIX)?.to_string();
            let value = serde_json::from_str(&cells.next()??).ok()?;
            Some((name, (value, cells.next()??)))
        })
        .collect())
}

/// Describes one editable setting. `env` is the value that this console process got from its
/// deployment; another service can have a different one.
fn describe_setting(
    spec: &SettingSpec,
    row: Option<&SavedRow>,
    env: Option<&str>,
    lock_for: impl Fn(&str) -> Option<LockReason>,
) -> Value {
    let mut item = json!(spec);
    let mut set = |key: &str, value: Value| {
        item[key] = value;
    };
    let saved = row.and_then(|(value, _)| value.get("value")).and_then(Value::as_str);
    let secret_saved = spec.is_secret()
        && row.is_some_and(|(value, _)| value.get("configured") == Some(&Value::Bool(true)));
    let has_saved = saved.is_some() || secret_saved;
    // An empty string stands for "any value that turns the setting on".
    let lock = lock_for(saved.unwrap_or_default());
    let source = match (has_saved, lock, env) {
        (true, None, _) => "saved",
        (_, _, Some(_)) => "deployment",
        _ => "not_set",
    };
    set("source", json!(source));
    set("saved", json!(has_saved));
    set("lock", json!(lock));
    set("updated_at", json!(row.filter(|_| has_saved).map(|(_, at)| at)));
    if !spec.is_secret() {
        set("saved_value", json!(saved));
        set("deployment_value", json!(env.map(shorten)));
    }
    item
}

fn describe_status(spec: &SettingSpec) -> Value {
    json!({
        "name": spec.name,
        "group": spec.group,
        "label_ko": spec.label_ko,
        "label_en": spec.label_en,
        "help_ko": spec.help_ko,
        "help_en": spec.help_en,
        "value": env_value(&spec.name).as_deref().map(shorten),
    })
}

pub(super) async fn api_settings_environment_variables(State(state): State<AppState>) -> Response {
    let rows = if state.db.is_configured() { saved_rows(&state).await.ok() } else { None };
    let known = rows.is_some();
    let rows = rows.unwrap_or_default();
    let catalog = runtime_settings::catalog();
    let settings: Vec<Value> = catalog
        .editable()
        .map(|spec| {
            describe_setting(spec, rows.get(&spec.name), env_value(&spec.name).as_deref(), |saved| {
                runtime_settings::current_lock_reason(spec, saved)
            })
        })
        .collect();
    let of_class = |class: SettingClass| catalog.variables.iter().filter(move |s| s.class == class);
    let status: Vec<Value> = of_class(SettingClass::Status).map(describe_status).collect();
    let managed: Vec<Value> = of_class(SettingClass::Managed)
        .map(|spec| json!({ "name": spec.name, "panel": spec.panel }))
        .collect();
    let store = SecretStore::from_env();
    let store_error = store.as_ref().err().map(|code| {
        let (ko, en) = message(code);
        json!({ "code": code, "message_ko": ko, "message_en": en })
    });
    settings_json_response(
        StatusCode::OK,
        json!({
            "domain": "settings",
            "panel": PANEL,
            // Without the database the screen cannot say which values are saved.
            "measurement_status": if known { "measured" } else { "not-measured" },
            "measurement_state": if known { "measured" } else { "not-measured" },
            "writable": known && state.db.settings_mutations_allowed(),
            "deployed": runtime_settings::is_deployed_venue(),
            "refresh_seconds": runtime_settings_store::REFRESH_INTERVAL.as_secs(),
            "secret_store": { "kind": store.as_ref().ok().map(SecretStore::label), "error": store_error },
            "groups": catalog.groups,
            "settings": settings,
            "status": status,
            "managed": managed
        }),
    )
}

pub(super) async fn api_settings_environment_variables_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<EnvironmentSettingPatch>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(PANEL, status, code),
    };
    let idem = extract_idempotency_key(&headers, "settings-environment");
    match save_environment_setting(&state, &req.name, req.value.as_deref(), &actor, &idem).await {
        Ok(saved) => settings_json_response(StatusCode::OK, saved),
        Err(response) => *response,
    }
}

/// Saves one registered setting, or removes the saved value when `value` is `None`. Other settings
/// screens use it too, so a value has one place. The caller checks who may change it.
pub(super) async fn save_environment_setting(
    state: &AppState,
    name: &str,
    value: Option<&str>,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, Box<Response>> {
    let refuse = |status, code: &str| Box::new(refusal(status, code));
    let Some(spec) = runtime_settings::catalog().get(name).filter(|spec| spec.is_editable()) else {
        return Err(refuse(StatusCode::NOT_FOUND, "unknown_setting"));
    };
    let clean = value
        .map(|raw| runtime_settings::normalize_value(spec, raw))
        .transpose()
        .map_err(|error| {
            Box::new(refusal_with(
                StatusCode::BAD_REQUEST,
                error.code,
                error.message_ko,
                error.message_en,
            ))
        })?;
    let lock = runtime_settings::current_lock_reason(spec, clean.as_deref().unwrap_or("off"));
    if lock == Some(LockReason::LockedByDeployment) {
        return Err(refuse(StatusCode::CONFLICT, "locked_by_deployment"));
    }
    if !state.db.settings_mutations_allowed() {
        return Err(refuse(StatusCode::SERVICE_UNAVAILABLE, "settings_writes_disabled"));
    }
    let payload = if spec.is_secret() {
        let store = SecretStore::from_env()
            .map_err(|code| refuse(StatusCode::SERVICE_UNAVAILABLE, code))?;
        store
            .save(spec, clean.as_deref())
            .await
            .map_err(|code| refuse(StatusCode::BAD_GATEWAY, code))?;
        json!({ "configured": clean.is_some(), "store": store.label() })
    } else {
        json!({ "value": clean })
    };
    let receipt = state
        .db
        .execute_audited_kv_mutation(
            &format!("{SETTING_KEY_PREFIX}{}", spec.name),
            &payload.to_string(),
            actor,
            if clean.is_some() { "settings.environment.set" } else { "settings.environment.reset" },
            &format!("{idempotency_key}:{}", spec.name),
        )
        .await
        .map_err(|error| Box::new(settings_persistence_failure(PANEL, &error)))?;
    let reloaded = state.db.reload_saved_settings().await.is_ok();
    Ok(json!({
        "domain": "settings",
        "panel": PANEL,
        "name": spec.name,
        "persisted": true,
        "saved": clean.is_some(),
        "restart_required": spec.apply == Some(ApplyMode::Restart),
        "services": spec.services,
        "lock": lock,
        "console_reloaded": reloaded,
        "db_receipt": receipt
    }))
}

/// Saves the values of a channel setup screen. A local run also keeps them in the private env file
/// that the local channel processes watch.
pub(super) async fn save_channel_settings(
    state: &AppState,
    updates: &[(&str, &str)],
    actor: &str,
    idempotency_key: &str,
) -> Result<Vec<String>, Box<Response>> {
    for (name, value) in updates {
        save_environment_setting(state, name, Some(value), actor, idempotency_key).await?;
    }
    if !runtime_settings::is_deployed_venue() {
        upsert_local_channel_edge_env_vars(&state.workspace_root, updates)
            .map_err(|_| Box::new(refusal(StatusCode::INTERNAL_SERVER_ERROR, "secret_file_write_failed")))?;
    }
    Ok(updates.iter().map(|(name, _)| (*name).to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str) -> &'static SettingSpec {
        runtime_settings::catalog().get(name).expect("registered")
    }

    fn row(value: Value) -> SavedRow {
        (value, String::from("2026-01-01T00:00:00Z"))
    }

    #[test]
    fn a_saved_value_wins_and_a_reset_returns_to_the_deployment() {
        let saved = row(json!({"value": "smtp.example.com"}));
        let item = describe_setting(spec("FDAI_SMTP_HOST"), Some(&saved), Some("old.example.com"), |_| None);
        assert_eq!((&item["source"], &item["saved_value"]), (&json!("saved"), &json!("smtp.example.com")));

        let reset = row(json!({"value": null}));
        let item = describe_setting(spec("FDAI_SMTP_HOST"), Some(&reset), Some("old.example.com"), |_| None);
        assert_eq!((&item["source"], &item["updated_at"]), (&json!("deployment"), &Value::Null));

        let locked = describe_setting(spec("FDAI_SMTP_HOST"), Some(&saved), None, |_| {
            Some(LockReason::LockedByDeployment)
        });
        assert_eq!((&locked["source"], &locked["lock"]), (&json!("not_set"), &json!("locked_by_deployment")));
    }

    #[test]
    fn a_secret_never_leaves_the_server() {
        let leaked = "do-not-show";
        let saved = row(json!({"configured": true, "value": leaked}));
        let item = describe_setting(spec("NVD_API_KEY"), Some(&saved), Some(leaked), |_| None);
        assert_eq!((&item["source"], &item["saved"]), (&json!("saved"), &json!(true)));
        assert!(!item.to_string().contains(leaked));
    }

    #[tokio::test]
    async fn refuses_unknown_and_invalid_settings_before_it_saves() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let state = AppState::from_repo_root(root, "http://127.0.0.1:59996".to_string());
        for (name, value, status) in [
            ("FDAI_DATABASE_URL", "x", StatusCode::NOT_FOUND),
            ("FDAI_ENTRA_TENANT_ID", "x", StatusCode::NOT_FOUND),
            ("FDAI_SMTP_PORT", "99999999", StatusCode::BAD_REQUEST),
            ("FDAI_SMTP_PORT", "25", StatusCode::SERVICE_UNAVAILABLE),
            ("NVD_API_KEY", "0123456789abcdef", StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let refused = save_environment_setting(&state, name, Some(value), "test", "test").await;
            assert_eq!(refused.expect_err(name).status(), status, "{name}");
        }
    }
}
