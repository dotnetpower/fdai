// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Loads the values that operators save in the console into this process, and stores secrets.
//!
//! Plain values live in `state_kv`. Secrets never enter the database. A deployment keeps all entered
//! secrets as JSON in one Key Vault secret, so each service needs access to that secret only. A service
//! reads that secret itself, because Container Apps can take up to half an hour to renew the mounted
//! copy; the copy serves when the vault does not answer. A developer machine keeps one private file per
//! secret under `.fdai`. The console writes to Key Vault or to that private directory.

use fdai_adapter_cloud::key_vault::KeyVaultAddress;
use fdai_adapter_cloud::KeylessAzureAdapter;
use fdai_adapter_postgres::{PgConnectionConfig, PgWireClient};
use fdai_contracts::runtime_settings::{
    self, secret_object_name, SettingSpec, KEY_VAULT_URI_ENV, MENU_KEYS, MENU_MODELS_KEY,
    SECRET_DIR_ENV, SETTING_KEY_PREFIX,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

/// How long a change can take to reach a running service.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(30);
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
const LOCAL_SECRET_DIR: &str = ".fdai/settings-secrets";
/// The Key Vault secret, and the file of its mount, that holds all entered secrets as `{name: value}`.
/// `scripts/deployment/azure/lib/key-vault.sh` creates it and grants the access.
const SECRET_BUNDLE: &str = "fdai-settings-secrets";
/// Key Vault refuses a larger value.
const MAX_BUNDLE_BYTES: usize = 25_000;
const BUNDLE_WRITE_ATTEMPTS: usize = 3;

/// Loads the saved settings once and then keeps them fresh. Call it before a service reads its
/// configuration. A service without a database, or with one that does not answer, starts with the
/// values of its deployment and picks up the saved ones when the database answers.
pub async fn load_and_watch_from_env() {
    if let Some(config) = database_from_env() {
        load_and_watch(config).await;
    }
}

/// The database of the installation that this service belongs to.
#[must_use]
pub fn database_from_env() -> Option<PgConnectionConfig> {
    ["FDAI_DATABASE_URL", "FDAI_STATE_STORE_DSN"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|dsn| !dsn.trim().is_empty())
        .and_then(|dsn| PgConnectionConfig::from_dsn(dsn.trim()).ok())
}

pub async fn load_and_watch(config: PgConnectionConfig) {
    if let Err(code) = refresh(&config).await {
        eprintln!("saved settings are not loaded yet ({code}); using the deployment values");
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(REFRESH_INTERVAL).await;
            // Keep the last good values when the database does not answer.
            let _ = refresh(&config).await;
        }
    });
}

/// Reads all saved values and installs them in this process.
///
/// # Errors
/// Returns a stable code when the database does not answer. The installed values stay unchanged.
pub async fn refresh(config: &PgConnectionConfig) -> Result<usize, &'static str> {
    // Every literal is a constant of this program.
    let menu_keys = MENU_KEYS.map(|key| format!("'{key}'")).join(", ");
    let sql = format!(
        "SELECT key, value::text FROM state_kv \
         WHERE starts_with(key, '{SETTING_KEY_PREFIX}') OR key IN ({menu_keys})"
    );
    let result = tokio::time::timeout(QUERY_TIMEOUT, PgWireClient::query_once(config, &sql))
        .await
        .map_err(|_| "database_timeout")?
        .map_err(|_| "database_unavailable")?;
    let rows = result.rows.into_iter().filter_map(|row| {
        let mut cells = row.into_iter();
        let key = cells.next()??;
        let value = serde_json::from_str::<Value>(&cells.next()??).ok()?;
        Some((key, value))
    });
    let (mut values, menu) = split_rows(rows);
    if let Some(secrets) = read_secrets().await {
        values.extend(secrets);
    }
    runtime_settings::install_menu_rows(menu);
    Ok(runtime_settings::install_saved_values(values))
}

fn split_rows(
    rows: impl IntoIterator<Item = (String, Value)>,
) -> (BTreeMap<String, String>, BTreeMap<String, Value>) {
    let mut values = BTreeMap::new();
    let mut menu = BTreeMap::new();
    for (key, row) in rows {
        if let Some(name) = key.strip_prefix(SETTING_KEY_PREFIX) {
            // A secret row records only that a secret was saved, so it has no `value`.
            if let Some(value) = row.get("value").and_then(Value::as_str) {
                values.insert(name.to_string(), value.to_string());
            }
        } else {
            menu.insert(key, row);
        }
    }
    // The model screen saved its choice before the settings rows existed.
    let has_model_row =
        ["AZURE_OPENAI_DEPLOYMENT_NAME", "FDAI_NARRATOR_AUTO_SELECT"].iter().any(|n| values.contains_key(*n));
    if !has_model_row {
        let choice = menu
            .get(MENU_MODELS_KEY)
            .and_then(|row| row.get("narrator_deployment"))
            .and_then(Value::as_str);
        if let Some(choice) = choice {
            values.extend(chat_model_settings(choice));
        }
    }
    (values, menu)
}

/// Settings that make chat use the model an operator picked. `auto` returns to automatic selection.
#[must_use]
pub fn chat_model_settings(choice: &str) -> Vec<(String, String)> {
    let choice = choice.trim();
    let auto = choice.is_empty() || choice.eq_ignore_ascii_case("auto");
    let mut settings = vec![(String::from("FDAI_NARRATOR_AUTO_SELECT"), auto.to_string())];
    if !auto {
        settings.push((String::from("AZURE_OPENAI_DEPLOYMENT_NAME"), choice.to_string()));
    }
    settings
}

/// Directory that holds one file per secret.
#[must_use]
pub fn secret_dir() -> Option<PathBuf> {
    let configured = std::env::var(SECRET_DIR_ENV)
        .ok()
        .map(|raw| raw.trim().to_string())
        .filter(|raw| !raw.is_empty());
    match configured {
        Some(dir) => Some(PathBuf::from(dir)),
        None if runtime_settings::is_deployed_venue() => None,
        None => Some(PathBuf::from(LOCAL_SECRET_DIR)),
    }
}

type Secrets = Vec<(String, String)>;

async fn read_secrets() -> Option<Secrets> {
    /// The last answer of the vault. The mounted copy can be older than it.
    static LAST_READ: Mutex<Option<Secrets>> = Mutex::new(None);
    let from_vault = match SecretStore::from_env() {
        Ok(SecretStore::KeyVault(vault)) => read_vault_bundle(&vault).await,
        _ => None,
    };
    let mut last = LAST_READ.lock().unwrap_or_else(PoisonError::into_inner);
    newest_secrets(from_vault, &mut last, || secret_dir().map(|dir| read_secret_files(&dir)))
}

fn newest_secrets(
    from_vault: Option<Secrets>,
    last: &mut Option<Secrets>,
    mounted: impl FnOnce() -> Option<Secrets>,
) -> Option<Secrets> {
    if from_vault.is_some() {
        *last = from_vault;
    }
    last.clone().or_else(mounted)
}

async fn read_vault_bundle(vault: &KeyVaultAddress) -> Option<Secrets> {
    // One adapter keeps the sign-in token between reads.
    static ADAPTER: OnceLock<Option<KeylessAzureAdapter>> = OnceLock::new();
    let adapter = ADAPTER.get_or_init(|| KeylessAzureAdapter::try_new(None).ok()).as_ref()?;
    let read = adapter.get_key_vault_secret(vault, SECRET_BUNDLE);
    let raw = tokio::time::timeout(QUERY_TIMEOUT, read).await.ok()?.ok()??;
    parse_bundle(&raw).ok().map(registered_secrets)
}

fn registered_secrets(bundle: BTreeMap<String, String>) -> Secrets {
    let known = |name: &str| runtime_settings::catalog().get(name).is_some_and(SettingSpec::is_secret);
    bundle.into_iter().filter(|(name, _)| known(name)).collect()
}

fn read_secret_files(dir: &Path) -> Secrets {
    let bundle = std::fs::read_to_string(dir.join(SECRET_BUNDLE))
        .ok()
        .and_then(|raw| parse_bundle(&raw).ok())
        .unwrap_or_default();
    let mut secrets = registered_secrets(bundle);
    let files = runtime_settings::catalog()
        .editable()
        .filter(|spec| spec.is_secret())
        .filter_map(|spec| {
            let raw = std::fs::read_to_string(dir.join(secret_object_name(&spec.name))).ok()?;
            Some((spec.name.clone(), raw.trim().to_string()))
        });
    secrets.extend(files);
    secrets
}

fn parse_bundle(raw: &str) -> Result<BTreeMap<String, String>, &'static str> {
    serde_json::from_str(raw.trim()).map_err(|_| "secret_bundle_invalid")
}

fn bundle_with(
    current: Option<&str>,
    name: &str,
    value: Option<&str>,
) -> Result<String, &'static str> {
    let mut bundle = current.map_or_else(|| Ok(BTreeMap::new()), parse_bundle)?;
    match value {
        Some(value) => bundle.insert(name.to_string(), value.to_string()),
        None => bundle.remove(name),
    };
    let next = serde_json::to_string(&bundle).map_err(|_| "secret_bundle_invalid")?;
    if next.len() > MAX_BUNDLE_BYTES {
        return Err("secret_bundle_full");
    }
    Ok(next)
}

/// Changes one entry of the bundle. Key Vault has no conditional write, so a change by another
/// service at the same moment can replace this one: read it back, and try again when it is gone.
async fn save_to_bundle(
    adapter: &KeylessAzureAdapter,
    vault: &KeyVaultAddress,
    name: &str,
    value: Option<&str>,
) -> Result<(), &'static str> {
    static ONE_WRITER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = ONE_WRITER.lock().await;
    for _ in 0..BUNDLE_WRITE_ATTEMPTS {
        let current = adapter.get_key_vault_secret(vault, SECRET_BUNDLE).await?;
        let next = bundle_with(current.as_deref(), name, value)?;
        adapter.set_key_vault_secret(vault, SECRET_BUNDLE, &next).await?;
        let stored = adapter.get_key_vault_secret(vault, SECRET_BUNDLE).await?.unwrap_or_default();
        if parse_bundle(&stored)?.get(name).map(String::as_str) == value {
            return Ok(());
        }
    }
    Err("secret_bundle_busy")
}

/// Where the console stores a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretStore {
    KeyVault(KeyVaultAddress),
    LocalDir(PathBuf),
}

impl SecretStore {
    /// # Errors
    /// Returns a stable code when this deployment has no place for secrets.
    pub fn from_env() -> Result<Self, &'static str> {
        let vault = std::env::var(KEY_VAULT_URI_ENV).unwrap_or_default();
        Self::select(&vault, secret_dir(), runtime_settings::is_deployed_venue())
    }

    fn select(vault: &str, dir: Option<PathBuf>, deployed: bool) -> Result<Self, &'static str> {
        match (vault.trim(), dir) {
            ("", Some(dir)) if !deployed => Ok(Self::LocalDir(dir)),
            ("", _) => Err("secret_store_not_configured"),
            // Without the mount, a service that starts while the vault is unreachable has no secrets.
            (_, None) => Err("secret_mount_not_configured"),
            (vault, Some(_)) => KeyVaultAddress::parse(vault)
                .map(Self::KeyVault)
                .ok_or("key_vault_address_invalid"),
        }
    }

    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::KeyVault(_) => "key_vault",
            Self::LocalDir(_) => "local_private_directory",
        }
    }

    /// Stores a secret, or clears it when `value` is `None`.
    ///
    /// # Errors
    /// Returns a stable code that never contains the secret.
    pub async fn save(&self, spec: &SettingSpec, value: Option<&str>) -> Result<(), &'static str> {
        if !spec.is_secret() {
            return Err("not_a_secret");
        }
        match self {
            Self::KeyVault(vault) => {
                let adapter =
                    KeylessAzureAdapter::try_new(None).map_err(|_| "azure_adapter_unavailable")?;
                save_to_bundle(&adapter, vault, &spec.name, value).await
            }
            Self::LocalDir(dir) => write_private_file(dir, &secret_object_name(&spec.name), value)
                .map_err(|_| "secret_file_write_failed"),
        }
    }
}

fn write_private_file(dir: &Path, name: &str, value: Option<&str>) -> std::io::Result<()> {
    let target = dir.join(name);
    let Some(value) = value else {
        return match std::fs::remove_file(target) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    create_private_dir(dir)?;
    let staged = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&staged);
    let written = write_new_private_file(&staged, value).and_then(|()| std::fs::rename(&staged, &target));
    if written.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    written
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(unix)]
fn write_new_private_file(path: &Path, value: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(value.as_bytes())?;
    file.sync_all()
}

#[cfg(not(unix))]
fn create_private_dir(_dir: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(not(unix))]
fn write_new_private_file(_path: &Path, _value: &str) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rows_split_into_values_and_menu_choices() {
        let (values, menu) = split_rows([
            (format!("{SETTING_KEY_PREFIX}FDAI_SMTP_PORT"), json!({"value": "25"})),
            (format!("{SETTING_KEY_PREFIX}FDAI_SMTP_HOST"), json!({"value": null})),
            (format!("{SETTING_KEY_PREFIX}NVD_API_KEY"), json!({"configured": true})),
            (String::from(MENU_MODELS_KEY), json!({"narrator_deployment": "chat-fast"})),
        ]);
        assert_eq!(values.get("FDAI_SMTP_PORT").map(String::as_str), Some("25"));
        assert!(!values.contains_key("FDAI_SMTP_HOST") && !values.contains_key("NVD_API_KEY"));
        assert_eq!(values.get("AZURE_OPENAI_DEPLOYMENT_NAME").map(String::as_str), Some("chat-fast"));
        assert_eq!(values.get("FDAI_NARRATOR_AUTO_SELECT").map(String::as_str), Some("false"));
        assert!(menu.contains_key(MENU_MODELS_KEY));
    }

    #[test]
    fn a_saved_model_setting_wins_over_the_older_menu_choice() {
        let (values, _) = split_rows([
            (format!("{SETTING_KEY_PREFIX}FDAI_NARRATOR_AUTO_SELECT"), json!({"value": "true"})),
            (String::from(MENU_MODELS_KEY), json!({"narrator_deployment": "chat-fast"})),
        ]);
        assert_eq!(values.get("FDAI_NARRATOR_AUTO_SELECT").map(String::as_str), Some("true"));
        assert!(!values.contains_key("AZURE_OPENAI_DEPLOYMENT_NAME"));
    }

    #[test]
    fn a_deployment_without_a_vault_refuses_secrets() {
        let dir = || Some(PathBuf::from("/mnt/settings"));
        let vault = "https://my-vault.vault.azure.net";
        assert_eq!(SecretStore::select("", dir(), true), Err("secret_store_not_configured"));
        assert_eq!(SecretStore::select(vault, None, true), Err("secret_mount_not_configured"));
        assert_eq!(
            SecretStore::select("https://example.com", dir(), true),
            Err("key_vault_address_invalid")
        );
        assert!(matches!(SecretStore::select(vault, dir(), true), Ok(SecretStore::KeyVault(_))));
        assert!(matches!(SecretStore::select("", dir(), false), Ok(SecretStore::LocalDir(_))));
    }

    #[test]
    fn a_bundle_keeps_other_secrets_and_is_read_from_the_mount() {
        let one = bundle_with(None, "NVD_API_KEY", Some("first-value")).expect("new bundle");
        let two = bundle_with(Some(&one), "FDAI_SMTP_HOST", Some("not-a-secret")).expect("second entry");
        let dir = std::env::temp_dir().join(format!("fdai-settings-bundle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join(SECRET_BUNDLE), &two).expect("mount");
        let read = read_secret_files(&dir);
        std::fs::remove_dir_all(&dir).expect("cleanup");
        assert_eq!(read, vec![(String::from("NVD_API_KEY"), String::from("first-value"))]);

        let cleared = bundle_with(Some(&one), "NVD_API_KEY", None).expect("clear");
        assert_eq!(cleared, "{}");
        // An unreadable bundle holds secrets of others, so it is never replaced.
        assert_eq!(bundle_with(Some("oops"), "NVD_API_KEY", Some("x")), Err("secret_bundle_invalid"));
        let large = "x".repeat(MAX_BUNDLE_BYTES);
        assert_eq!(bundle_with(None, "NVD_API_KEY", Some(&large)), Err("secret_bundle_full"));
    }

    #[test]
    fn a_vault_answer_wins_and_outlives_an_unreachable_vault() {
        let secret = |value: &str| Some(vec![(String::from("NVD_API_KEY"), String::from(value))]);
        let mounted = || secret("older-copy");
        let mut last = None;
        assert_eq!(newest_secrets(None, &mut last, mounted), secret("older-copy"));
        assert_eq!(newest_secrets(secret("saved"), &mut last, mounted), secret("saved"));
        assert_eq!(newest_secrets(None, &mut last, mounted), secret("saved"));
        // A cleared secret stays cleared, although the mounted copy still has it.
        assert_eq!(newest_secrets(Some(vec![]), &mut last, mounted), Some(vec![]));
        assert_eq!(newest_secrets(None, &mut last, mounted), Some(vec![]));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn local_secrets_are_private_replaceable_and_removable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("fdai-settings-{}", std::process::id()));
        let store = SecretStore::LocalDir(dir.clone());
        let spec = runtime_settings::catalog().get("NVD_API_KEY").expect("registered");
        store.save(spec, Some("first-value")).await.expect("save");
        store.save(spec, Some("second-value")).await.expect("replace");

        let file = dir.join("nvd-api-key");
        let mode = |path: &Path| std::fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!((mode(&dir), mode(&file)), (0o700, 0o600));
        assert_eq!(
            read_secret_files(&dir),
            vec![(String::from("NVD_API_KEY"), String::from("second-value"))]
        );
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 1, "no staged file remains");

        store.save(spec, None).await.expect("clear");
        store.save(spec, None).await.expect("clear twice");
        assert!(read_secret_files(&dir).is_empty());
        let plain = runtime_settings::catalog().get("FDAI_SMTP_HOST").expect("registered");
        assert_eq!(store.save(plain, Some("x")).await, Err("not_a_secret"));
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
