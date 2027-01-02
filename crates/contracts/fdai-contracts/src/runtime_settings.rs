// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One registry for every environment variable that the Rust services read, and one lookup that
//! prefers the value an operator saved in the console over the value the deployment set.
//!
//! `config/runtime-settings-catalog.json` lists each variable once. Its `class` decides who owns it:
//!
//! - `setting` and `secret`: an operator can change it in the console.
//! - `managed`: another settings screen owns it.
//! - `status`: a security boundary or deployment fact. The console shows it but never changes it.
//! - `deployment`: only the deployment sets it (addresses, credentials between services, paths).
//! - `reference`: code names it without using it as configuration.
//!
//! Services call [`var`] instead of `std::env::var`. A background loader outside this crate reads the
//! saved values and calls [`install_saved_values`].

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::env::VarError;
use std::net::IpAddr;
use std::sync::{OnceLock, RwLock};

const RAW_CATALOG_JSON: &str = include_str!("../../../../config/runtime-settings-catalog.json");

/// Each saved setting is its own `state_kv` row, so two people who change two settings at the same
/// time cannot overwrite each other.
pub const SETTING_KEY_PREFIX: &str = "settings:env:v1:";
/// Names that the deployment keeps under its own control, separated by commas. `*` locks all.
pub const LOCKED_NAMES_ENV: &str = "FDAI_SETTINGS_LOCKED";
/// Directory with one file per secret. A Key Vault CSI mount and the local store share this layout.
pub const SECRET_DIR_ENV: &str = "FDAI_SETTINGS_SECRET_DIR";
/// Vault that receives secrets saved in the console, for example `https://name.vault.azure.net`.
pub const KEY_VAULT_URI_ENV: &str = "FDAI_SETTINGS_KEY_VAULT_URI";

const EXECUTION_VENUE_ENV: &str = "FDAI_EXECUTION_VENUE";
pub const MAX_VALUE_LEN: usize = 16 * 1024;
const MAX_LIST_ITEMS: usize = 256;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SettingClass {
    Setting,
    Secret,
    Managed,
    Status,
    Deployment,
    Reference,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    #[default]
    Text,
    Token,
    TokenList,
    Bool,
    Int,
    Enum,
    HttpsUrl,
    HttpsUrlList,
    Host,
    HostList,
    DomainList,
    Id,
    IdList,
    Guid,
    GuidList,
    CidrList,
    Email,
    EmailList,
    JsonObject,
    Secret,
    SecretUrl,
    SecretJson,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApplyMode {
    /// The service reads the value each time, so a change works after the next refresh.
    Live,
    /// The service reads the value once when it starts.
    Restart,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SettingSpec {
    pub name: String,
    pub class: SettingClass,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub kind: SettingKind,
    #[serde(default)]
    pub label_ko: String,
    #[serde(default)]
    pub label_en: String,
    #[serde(default)]
    pub help_ko: String,
    #[serde(default)]
    pub help_en: String,
    #[serde(default)]
    pub services: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apply: Option<ApplyMode>,
    #[serde(default)]
    pub advanced: bool,
    /// The value lets a service send alerts or call a model. See [`var`].
    #[serde(default)]
    pub outbound: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Settings screen that owns a `managed` value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    /// Why a `deployment` value stays out of the console.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl SettingSpec {
    #[must_use]
    pub fn is_editable(&self) -> bool {
        matches!(self.class, SettingClass::Setting | SettingClass::Secret)
    }

    #[must_use]
    pub fn is_secret(&self) -> bool {
        self.class == SettingClass::Secret
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SettingGroup {
    pub id: String,
    pub label_ko: String,
    pub label_en: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RuntimeSettingsCatalog {
    pub schema_version: String,
    pub groups: Vec<SettingGroup>,
    pub variables: Vec<SettingSpec>,
    #[serde(skip)]
    index: BTreeMap<String, usize>,
}

impl RuntimeSettingsCatalog {
    fn from_json(raw: &str) -> Result<Self, String> {
        let mut catalog: Self = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        for (position, spec) in catalog.variables.iter().enumerate() {
            if catalog.index.insert(spec.name.clone(), position).is_some() {
                return Err(format!("{} is registered twice", spec.name));
            }
        }
        Ok(catalog)
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&SettingSpec> {
        self.index.get(name).map(|position| &self.variables[*position])
    }

    /// Settings that an operator can change in the console.
    pub fn editable(&self) -> impl Iterator<Item = &SettingSpec> {
        self.variables.iter().filter(|spec| spec.is_editable())
    }
}

/// The parsed registry. An unreadable registry yields no entries, so every lookup then uses the
/// environment; the tests of this module fail first.
#[must_use]
pub fn catalog() -> &'static RuntimeSettingsCatalog {
    static CATALOG: OnceLock<RuntimeSettingsCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        RuntimeSettingsCatalog::from_json(RAW_CATALOG_JSON).unwrap_or_else(|_| {
            RuntimeSettingsCatalog {
                schema_version: String::new(),
                groups: Vec::new(),
                variables: Vec::new(),
                index: BTreeMap::new(),
            }
        })
    })
}

fn saved_values() -> &'static RwLock<BTreeMap<String, String>> {
    static SAVED: OnceLock<RwLock<BTreeMap<String, String>>> = OnceLock::new();
    SAVED.get_or_init(|| RwLock::new(BTreeMap::new()))
}

/// Replaces the saved values of this process and returns how many it accepted. Drops every name that
/// the registry does not let an operator change and every value that fails validation, so a bad row
/// falls back to the deployment value.
pub fn install_saved_values(values: impl IntoIterator<Item = (String, String)>) -> usize {
    let accepted: BTreeMap<String, String> = values
        .into_iter()
        .filter_map(|(name, value)| {
            let spec = catalog().get(&name).filter(|spec| spec.is_editable())?;
            normalize_value(spec, &value).ok().map(|clean| (name, clean))
        })
        .collect();
    let count = accepted.len();
    *saved_values()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = accepted;
    count
}

/// Rows written by the other settings screens that services act on.
pub const MENU_RUNTIME_KEY: &str = "settings:runtime:v1";
pub const MENU_MODELS_KEY: &str = "settings:models:prefs:v1";
pub const MENU_INTEGRATIONS_KEY: &str = "settings:integrations:v1";
pub const MENU_GENERAL_KEY: &str = "settings:general:v1";
pub const MENU_KEYS: [&str; 4] =
    [MENU_RUNTIME_KEY, MENU_MODELS_KEY, MENU_INTEGRATIONS_KEY, MENU_GENERAL_KEY];

fn menu_rows() -> &'static RwLock<BTreeMap<String, serde_json::Value>> {
    static ROWS: OnceLock<RwLock<BTreeMap<String, serde_json::Value>>> = OnceLock::new();
    ROWS.get_or_init(|| RwLock::new(BTreeMap::new()))
}

/// Replaces the menu rows of this process.
pub fn install_menu_rows(rows: impl IntoIterator<Item = (String, serde_json::Value)>) {
    *menu_rows()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = rows.into_iter().collect();
}

/// Reads one value that a settings screen saved, for example
/// `menu_value(MENU_RUNTIME_KEY, "/changes/turn_budget_sec")`.
#[must_use]
pub fn menu_value(key: &str, pointer: &str) -> Option<serde_json::Value> {
    menu_rows()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(key)?
        .pointer(pointer)
        .filter(|value| !value.is_null())
        .cloned()
}

/// The value that the installation set, also when a settings screen saved another one. Only for a
/// screen that offers the way back; a service reads [`var`].
#[must_use]
pub fn installed_value(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// The value that a settings screen saved, whether or not this process uses it.
#[must_use]
pub fn saved_value(name: &str) -> Option<String> {
    saved_values()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(name)
        .cloned()
}

/// Why this process does not use a saved value.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LockReason {
    /// The deployment lists the name in [`LOCKED_NAMES_ENV`].
    LockedByDeployment,
    /// A service outside a deployed environment may not start sending alerts or calling models.
    OutboundOffOutsideDeployment,
    /// This process works on a copy of the database, whose channels belong to the original.
    OffOnDatabaseCopy,
}

/// `on` lets a local service on a copy of the database use its channels after all.
pub const COPY_CHANNELS_ENV: &str = "FDAI_CHANNELS_ON_DATABASE_COPY";

const CHANNEL_NAMES: [&str; 13] = [
    "FDAI_SLACK_", "FDAI_TEAMS_", "FDAI_TELEGRAM_", "FDAI_SMTP_", "FDAI_ALERT_WEBHOOK_", "FDAI_ALERT_EMAIL_",
    "FDAI_ALERT_PAGERDUTY_", "FDAI_ALERT_SERVICENOW_", "FDAI_ALERT_AZURE_",
    "FDAI_EMAIL_WEBHOOK_", "FDAI_ACS_EMAIL_", "FDAI_GRAPH_MAIL_", "FDAI_MAIL_",
];

/// The runtime database of a computer is `fdai` on port 5432. Any other local one is a copy or a test.
fn is_local_copy(dsn: &str) -> bool {
    let Some((_, address)) = dsn.trim().split_once("://") else { return false };
    let address = address.split('?').next().unwrap_or_default();
    let (authority, name) = address.split_once('/').unwrap_or((address, ""));
    let authority = authority.rsplit('@').next().unwrap_or_default();
    crate::loopback::loopback_authority_host(authority).is_some()
        && (!(authority.ends_with(":5432") || !authority.trim_end_matches(']').contains(':')) || name != "fdai")
}

fn channel_is_off(name: &str, dsn: Option<&str>, allowed: bool, deployed: bool) -> bool {
    !deployed && !allowed && CHANNEL_NAMES.iter().any(|start| name.starts_with(start)) && dsn.is_some_and(is_local_copy)
}

/// Whether this process may not use the channel setting `name`, because its database is a local copy. A bot
/// answers one reader only, so a test service on a copy took the messages of the real one.
#[must_use]
pub fn is_channel_off(name: &str) -> bool {
    static TOLD: std::sync::Once = std::sync::Once::new();
    let dsn = ["FDAI_DATABASE_URL", "FDAI_STATE_STORE_DSN"].iter().find_map(|key| installed_value(key));
    let allowed = installed_value(COPY_CHANNELS_ENV).is_some_and(|v| v.eq_ignore_ascii_case("on"));
    let off = channel_is_off(name, dsn.as_deref(), allowed, is_deployed_venue());
    if off {
        TOLD.call_once(|| {
            eprintln!("channels are off: this service uses a copy of the database. {COPY_CHANNELS_ENV}=on turns them on.");
        });
    }
    off
}

/// Decides if a saved value applies. A saved value can always turn an outbound channel off. Outside a
/// deployed environment it can change a channel that the service already uses, but it cannot turn one
/// on, because a developer machine shares the settings of real people.
#[must_use]
pub fn lock_reason(
    spec: &SettingSpec,
    saved: &str,
    env_value: Option<&str>,
    locked_names: Option<&str>,
    deployed: bool,
) -> Option<LockReason> {
    let locked = locked_names.is_some_and(|raw| {
        raw.split(',')
            .map(str::trim)
            .any(|entry| entry == "*" || entry == spec.name)
    });
    if locked {
        return Some(LockReason::LockedByDeployment);
    }
    if !spec.outbound || deployed || is_off(saved) {
        return None;
    }
    let already_on = env_value.is_some_and(|v| !v.trim().is_empty() && !is_off(v));
    (!already_on).then_some(LockReason::OutboundOffOutsideDeployment)
}

fn is_off(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no" | "disabled"
    )
}

/// True when the deployment declares itself deployed. An unset or unknown venue counts as local.
#[must_use]
pub fn is_deployed_venue() -> bool {
    std::env::var(EXECUTION_VENUE_ENV).is_ok_and(|v| v.trim().eq_ignore_ascii_case("deployed"))
}

/// The lock that this process applies to a saved value.
#[must_use]
pub fn current_lock_reason(spec: &SettingSpec, saved: &str) -> Option<LockReason> {
    if is_channel_off(&spec.name) {
        return Some(LockReason::OffOnDatabaseCopy);
    }
    lock_reason(
        spec,
        saved,
        std::env::var(&spec.name).ok().as_deref(),
        std::env::var(LOCKED_NAMES_ENV).ok().as_deref(),
        is_deployed_venue(),
    )
}

/// Reads a setting. The saved value wins over the environment unless a lock applies. Any name without
/// a saved value behaves exactly like `std::env::var`.
///
/// # Errors
/// Returns the error of `std::env::var` when neither source has a value.
pub fn var(name: &str) -> Result<String, VarError> {
    if is_channel_off(name) {
        return Err(VarError::NotPresent);
    }
    if let Some(saved) = saved_value(name) {
        if let Some(spec) = catalog().get(name) {
            if current_lock_reason(spec, &saved).is_none() {
                return Ok(saved);
            }
        }
    }
    std::env::var(name)
}

/// Whether a switch is on. Without a readable value it is off.
#[must_use]
pub fn is_on(name: &str) -> bool {
    var(name).is_ok_and(|raw| matches!(raw.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidSetting {
    pub code: &'static str,
    pub message_ko: &'static str,
    pub message_en: &'static str,
}

const fn invalid(
    code: &'static str,
    message_ko: &'static str,
    message_en: &'static str,
) -> InvalidSetting {
    InvalidSetting { code, message_ko, message_en }
}

const EMPTY_VALUE: InvalidSetting =
    invalid("empty_value", "값을 입력하세요.", "Enter a value.");
const VALUE_TOO_LONG: InvalidSetting =
    invalid("value_too_long", "값이 너무 깁니다.", "The value is too long.");
const INVALID_BOOL: InvalidSetting =
    invalid("invalid_bool", "켜기 또는 끄기만 고를 수 있습니다.", "Choose on or off.");
const TOO_MANY_ITEMS: InvalidSetting =
    invalid("too_many_items", "항목이 너무 많습니다.", "There are too many items.");

/// Checks a value against its registry entry and returns the form to store. The message never repeats
/// the value, because the value can be a secret.
///
/// # Errors
/// Returns the reason when the value does not fit the entry.
pub fn normalize_value(spec: &SettingSpec, raw: &str) -> Result<String, InvalidSetting> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(EMPTY_VALUE);
    }
    if value.len() > MAX_VALUE_LEN {
        return Err(VALUE_TOO_LONG);
    }
    if value.chars().any(char::is_control) {
        return Err(invalid(
            "control_character",
            "줄바꿈이나 제어 문자는 넣을 수 없습니다.",
            "Line breaks and control characters are not allowed.",
        ));
    }
    if let Some(prefix) = spec.prefix.as_deref() {
        if !value.starts_with(prefix) {
            return Err(invalid(
                "wrong_prefix",
                "다른 종류의 토큰입니다. 시작 글자를 확인하세요.",
                "This is a different kind of token. Check how it starts.",
            ));
        }
    }
    let fits_telegram = match spec.name.as_str() {
        crate::telegram::BOT_TOKEN_SETTING => crate::telegram::is_bot_token(value),
        crate::telegram::CHAT_ID_SETTING => crate::telegram::is_chat_id(value),
        _ => true,
    };
    if !fits_telegram {
        return Err(invalid(
            "invalid_telegram_value",
            "Telegram 형식이 아닙니다. 봇 토큰은 123456789:AA..., 채팅 ID는 -1001234567890이나 @채널이름처럼 생겼습니다.",
            "This is not a Telegram value. A bot token looks like 123456789:AA..., a chat ID like -1001234567890 or @channelname.",
        ));
    }
    match spec.kind {
        SettingKind::Bool => match value.to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => Ok(String::from("true")),
            "0" | "false" | "off" | "no" => Ok(String::from("false")),
            _ => Err(INVALID_BOOL),
        },
        SettingKind::Int => {
            let in_range = value.parse::<i64>().ok().filter(|n| {
                spec.min.is_none_or(|min| *n >= min) && spec.max.is_none_or(|max| *n <= max)
            });
            in_range.map(|n| n.to_string()).ok_or(invalid(
                "out_of_range",
                "허용 범위의 숫자를 입력하세요.",
                "Enter a number in the allowed range.",
            ))
        }
        SettingKind::Enum => spec
            .options
            .iter()
            .find(|option| option.eq_ignore_ascii_case(value))
            .cloned()
            .ok_or(invalid(
                "unknown_option",
                "목록에 있는 값만 고를 수 있습니다.",
                "Choose a value from the list.",
            )),
        SettingKind::Text => checked(value, value.len() <= 256, TEXT_ERROR),
        SettingKind::Token => checked(value, is_token(value), TOKEN_ERROR),
        SettingKind::TokenList => list(spec, value, is_token, TOKEN_ERROR),
        SettingKind::HttpsUrl => {
            checked(value.trim_end_matches('/'), is_https_url(value), URL_ERROR)
        }
        SettingKind::HttpsUrlList => list(spec, value, is_https_url, URL_ERROR),
        SettingKind::Host => checked(value, is_host(value), HOST_ERROR),
        SettingKind::HostList => list(spec, value, is_host, HOST_ERROR),
        SettingKind::DomainList => list(
            spec,
            value,
            |item| {
                let bare = item.strip_prefix('.').unwrap_or(item);
                bare.contains('.') && is_host(bare)
            },
            HOST_ERROR,
        ),
        SettingKind::Id => checked(value, is_id(value), ID_ERROR),
        SettingKind::IdList => list(spec, value, is_id, ID_ERROR),
        SettingKind::Guid => checked(value, is_guid(value), GUID_ERROR),
        SettingKind::GuidList => list(spec, value, is_guid, GUID_ERROR),
        SettingKind::CidrList => list(
            spec,
            value,
            is_cidr,
            invalid(
                "invalid_cidr",
                "10.0.0.0/24 같은 네트워크 주소를 입력하세요.",
                "Enter a network such as 10.0.0.0/24.",
            ),
        ),
        SettingKind::Email => checked(value, is_email(value), EMAIL_ERROR),
        SettingKind::EmailList => list(spec, value, is_email, EMAIL_ERROR),
        SettingKind::JsonObject | SettingKind::SecretJson => {
            let is_object = serde_json::from_str::<serde_json::Value>(value)
                .is_ok_and(|parsed| parsed.is_object());
            checked(
                value,
                is_object,
                invalid("invalid_json", "JSON 객체를 입력하세요.", "Enter a JSON object."),
            )
        }
        SettingKind::Secret => checked(
            value,
            value.len() >= 8 && value.chars().all(|c| c.is_ascii_graphic() || c == ' '),
            invalid(
                "invalid_secret",
                "8자 이상의 영문·숫자·기호를 입력하세요.",
                "Enter at least 8 ASCII characters.",
            ),
        ),
        SettingKind::SecretUrl => checked(value, is_https_url(value), URL_ERROR),
    }
}

const TEXT_ERROR: InvalidSetting =
    invalid("value_too_long", "256자 이하로 입력하세요.", "Use at most 256 characters.");
const TOKEN_ERROR: InvalidSetting = invalid(
    "invalid_token",
    "공백 없이 영문, 숫자, 기호(. _ - : / @ | +)만 쓸 수 있습니다.",
    "Use letters, digits and . _ - : / @ | + without spaces.",
);
const URL_ERROR: InvalidSetting = invalid(
    "invalid_https_url",
    "사용자 정보가 없는 https:// 주소를 입력하세요.",
    "Enter an https:// address without user information.",
);
const HOST_ERROR: InvalidSetting = invalid(
    "invalid_host",
    "https:// 없이 서버 이름만 입력하세요.",
    "Enter a host name without https://.",
);
const ID_ERROR: InvalidSetting = invalid(
    "invalid_id",
    "영문, 숫자, 하이픈으로 된 ID를 입력하세요.",
    "Enter an ID made of letters, digits and hyphens.",
);
const GUID_ERROR: InvalidSetting = invalid(
    "invalid_guid",
    "00000000-0000-0000-0000-000000000000 형식의 ID를 입력하세요.",
    "Enter an ID such as 00000000-0000-0000-0000-000000000000.",
);
const EMAIL_ERROR: InvalidSetting =
    invalid("invalid_email", "메일 주소를 확인하세요.", "Check the email address.");

fn checked(value: &str, ok: bool, error: InvalidSetting) -> Result<String, InvalidSetting> {
    if ok { Ok(value.to_string()) } else { Err(error) }
}

fn list(
    spec: &SettingSpec,
    value: &str,
    accepts: impl Fn(&str) -> bool,
    error: InvalidSetting,
) -> Result<String, InvalidSetting> {
    let mut items: Vec<&str> = Vec::new();
    for item in value.split([',', ';', ' ']).map(str::trim).filter(|item| !item.is_empty()) {
        if !accepts(item) {
            return Err(error);
        }
        if !items.contains(&item) {
            items.push(item);
        }
    }
    if items.is_empty() {
        return Err(EMPTY_VALUE);
    }
    if items.len() > spec.max_items.unwrap_or(MAX_LIST_ITEMS) {
        return Err(TOO_MANY_ITEMS);
    }
    Ok(items.join(","))
}

fn is_token(raw: &str) -> bool {
    raw.len() <= 512
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-:/@|+".contains(c))
}

fn is_id(raw: &str) -> bool {
    (1..=128).contains(&raw.len()) && raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn is_guid(raw: &str) -> bool {
    raw.len() == 36
        && raw.char_indices().all(|(at, c)| match at {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

fn is_host(raw: &str) -> bool {
    let (host, port) = raw.split_once(':').map_or((raw, None), |(h, p)| (h, Some(p)));
    port.is_none_or(|p| p.parse::<u16>().is_ok_and(|n| n > 0))
        && (1..=253).contains(&host.len())
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
}

/// An `https` address of a service without anything behind its name, such as `https://example.service-now.com`.
#[must_use]
pub fn is_service_address(raw: &str) -> bool {
    is_https_url(raw) && !raw["https://".len()..].trim_end_matches('/').contains(['/', '?', '#'])
}

fn is_https_url(raw: &str) -> bool {
    let Some(rest) = raw.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    raw.len() <= 2048
        && is_host(authority)
        && raw.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\\' | '<' | '>'))
}

fn is_email(raw: &str) -> bool {
    raw.split_once('@').is_some_and(|(local, domain)| {
        (1..=64).contains(&local.len())
            && local.chars().all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c))
            && domain.contains('.')
            && !domain.contains(':')
            && is_host(domain)
    })
}

fn is_cidr(raw: &str) -> bool {
    let (address, bits) = raw.split_once('/').map_or((raw, None), |(a, b)| (a, Some(b)));
    address.parse::<IpAddr>().is_ok_and(|ip| {
        let max = if ip.is_ipv4() { 32 } else { 128 };
        bits.is_none_or(|b| b.parse::<u8>().is_ok_and(|n| n <= max))
    })
}

/// File name and Key Vault name of a secret. Key Vault allows only letters, digits and hyphens.
#[must_use]
pub fn secret_object_name(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

#[cfg(test)]
mod tests;
