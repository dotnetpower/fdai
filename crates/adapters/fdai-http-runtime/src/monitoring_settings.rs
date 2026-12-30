// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Settings of mandatory monitoring that an Owner changes in the Console.
//!
//! The deployment sets a policy once. The Console saves what an Owner adds to it, and Core reads the
//! rows, so nobody needs Terraform, a file, or a restart. A saved row survives an update, because the
//! update replaces the programs and their environment, and not the database.
#![deny(clippy::all)]

use crate::pg_adapter::pg_quote_literal;
use crate::rule_switch::SwitchedBy;
use serde_json::json;

/// One row per entry of a list, and one row per number.
pub const MONITORING_SETTING_KEY_PREFIX: &str = "operator-state:governance:monitoring-setting:";
/// One row per group that a person has gone through, also when nothing was allowed.
pub const MONITORING_REVIEW_KEY_PREFIX: &str = "operator-state:governance:monitoring-setting-review:";
/// One row per change. Core copies each row to the audit log and adds only the number of that entry.
pub const MONITORING_CHANGE_KEY_PREFIX: &str = "operator-state:governance:monitoring-setting-change:";
/// The same for a change that a person made in Azure with the Console, such as a log setting or a budget.
pub const AZURE_CHANGE_KEY_PREFIX: &str = "operator-state:governance:azure-setting-change:";

/// What a setting holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Names,
    /// A name with the largest accepted number.
    NamesWithLimit { max: u64 },
    /// One number that replaces the one of the deployment.
    Number { min: u64, max: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SettingKind {
    EgressAddress,
    AiModel,
    AiSku,
    AiSubscription,
    AiRegion,
    EmergencyAccount,
    SlotName,
    WebJob,
    KeyVaultCaller,
    /// Megabytes that one source may send out in one check.
    EgressVolumeMb,
    MassDelete,
    SecretReads,
    LogRetentionDays,
    /// `start * 100 + end`, so that nobody can save a start without its end.
    WorkHours,
    /// 1 when Saturday and Sunday are no working days.
    WorkWeekdaysOnly,
}

impl SettingKind {
    pub const ALL: [Self; 15] = [
        Self::EgressAddress,
        Self::AiModel,
        Self::AiSku,
        Self::AiSubscription,
        Self::AiRegion,
        Self::EmergencyAccount,
        Self::SlotName,
        Self::WebJob,
        Self::KeyVaultCaller,
        Self::EgressVolumeMb,
        Self::MassDelete,
        Self::SecretReads,
        Self::LogRetentionDays,
        Self::WorkHours,
        Self::WorkWeekdaysOnly,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EgressAddress => "egress_address",
            Self::AiModel => "ai_model",
            Self::AiSku => "ai_sku",
            Self::AiSubscription => "ai_subscription",
            Self::AiRegion => "ai_region",
            Self::EmergencyAccount => "emergency_account",
            Self::SlotName => "slot_name",
            Self::WebJob => "web_job",
            Self::KeyVaultCaller => "key_vault_caller",
            Self::EgressVolumeMb => "egress_volume_mb",
            Self::MassDelete => "mass_delete",
            Self::SecretReads => "secret_reads",
            Self::LogRetentionDays => "log_retention_days",
            Self::WorkHours => "work_hours",
            Self::WorkWeekdaysOnly => "work_weekdays_only",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == raw)
    }

    /// The part of the screen that shows it. A review covers one group.
    #[must_use]
    pub const fn group(self) -> &'static str {
        match self {
            Self::EgressAddress => "egress",
            Self::AiModel | Self::AiSku | Self::AiSubscription | Self::AiRegion => "ai",
            Self::EmergencyAccount => "emergency",
            Self::SlotName | Self::WebJob | Self::KeyVaultCaller => "apps",
            _ => "limits",
        }
    }

    /// The limits keep a number useful: none of them can silence a check completely.
    #[must_use]
    pub const fn shape(self) -> Shape {
        match self {
            Self::AiModel => Shape::NamesWithLimit { max: 100_000 },
            Self::EgressVolumeMb => Shape::Number { min: 10, max: 102_400 },
            Self::MassDelete => Shape::Number { min: 3, max: 200 },
            Self::SecretReads => Shape::Number { min: 5, max: 500 },
            Self::LogRetentionDays => Shape::Number { min: 30, max: 730 },
            Self::WorkHours => Shape::Number { min: 1, max: 2_324 },
            Self::WorkWeekdaysOnly => Shape::Number { min: 0, max: 1 },
            _ => Shape::Names,
        }
    }
}

/// `(start, end)` of the working hours in `amount`, when they make sense.
#[must_use]
pub const fn work_hours(amount: u64) -> Option<(u8, u8)> {
    let (start, end) = (amount / 100, amount % 100);
    if start < end && end <= 24 { Some((start as u8, end as u8)) } else { None }
}

/// Places where anybody can open an address of their own. One such address can be fine, but the whole
/// place never is.
const SHARED_PLACES: &[&str] = &[
    "blob.core.windows.net", "file.core.windows.net", "queue.core.windows.net", "table.core.windows.net",
    "dfs.core.windows.net", "web.core.windows.net", "azurewebsites.net", "azurecr.io", "vault.azure.net",
    "database.windows.net", "servicebus.windows.net", "azure-api.net", "azurefd.net", "azureedge.net",
    "cloudapp.azure.com", "cloudapp.net", "trafficmanager.net", "azurecontainerapps.io", "azurestaticapps.net",
    "openai.azure.com", "cognitiveservices.azure.com", "documents.azure.com", "sharepoint.com",
    "amazonaws.com", "cloudfront.net", "awsapprunner.com", "googleapis.com", "googleusercontent.com", "appspot.com",
    "run.app", "web.app", "firebaseapp.com", "github.io", "githubusercontent.com", "gitlab.io", "pages.dev",
    "workers.dev", "r2.dev", "r2.cloudflarestorage.com", "vercel.app", "netlify.app", "herokuapp.com", "onrender.com",
    "digitaloceanspaces.com", "backblazeb2.com", "wasabisys.com",
];

/// Services that people use to hand over files or messages, so data often leaves through them.
const HANDOVER_PLACES: &[&str] = &[
    "pastebin.com", "paste.ee", "ghostbin.com", "hastebin.com", "transfer.sh", "file.io", "gofile.io", "anonfiles.com",
    "mega.nz", "mega.io", "dropbox.com", "dropboxapi.com", "box.com", "wetransfer.com", "mediafire.com", "sendspace.com",
    "api.telegram.org", "discord.com", "discordapp.com", "ngrok.io", "ngrok-free.app", "ngrok.app", "trycloudflare.com",
    "webhook.site", "requestbin.com", "pipedream.net", "oast.fun", "oast.pro", "interact.sh", "burpcollaborator.net",
    "duckdns.org", "no-ip.org", "ddns.net", "drive.google.com",
];

/// Endings that belong to a country or to a whole platform and to no company.
const PUBLIC_ENDINGS: &[&str] = &[
    "co.kr", "or.kr", "go.kr", "ac.kr", "re.kr", "ne.kr", "co.jp", "ne.jp", "co.uk", "org.uk", "com.au", "com.cn",
    "com.hk", "com.sg", "com.tw", "com.br", "co.in", "azure.com", "azure.net", "windows.net", "microsoft.com",
    "google.com", "cloudflare.com", "amazon.com",
];

fn within(name: &str, place: &str) -> bool {
    name.strip_suffix(place).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Why a person should look twice before allowing `name`. The screen explains the code.
#[must_use]
pub fn egress_caution(name: &str) -> Option<&'static str> {
    if name.split('/').next().is_some_and(|ip| ip.parse::<std::net::Ipv4Addr>().is_ok()) {
        Some("ip")
    } else if HANDOVER_PLACES.iter().any(|place| within(name, place)) {
        Some("handover")
    } else if SHARED_PLACES.iter().any(|place| within(name, place)) {
        Some("shared")
    } else {
        None
    }
}

/// One address, or a range of at most 65,536 addresses. The whole of a shared place, a country ending
/// and a wildcard are no answer to the question which address is allowed.
fn egress_address(raw: &str) -> Option<String> {
    if let Some((ip, bits)) = raw.split_once('/').or_else(|| raw.parse::<std::net::Ipv4Addr>().is_ok().then_some((raw, "32"))) {
        let (ip, bits) = (ip.parse::<std::net::Ipv4Addr>().ok()?, bits.parse::<u32>().ok()?);
        let private = ip.is_private();
        let mask = u32::MAX.checked_shl(32_u32.checked_sub(bits)?).unwrap_or(0);
        let first = std::net::Ipv4Addr::from(u32::from(ip) & mask);
        let usable = !ip.is_loopback() && !ip.is_unspecified() && !ip.is_multicast();
        return (usable && (bits >= 16 || (private && bits >= 8))).then(|| format!("{first}/{bits}"));
    }
    let labels: Vec<&str> = raw.split('.').collect();
    let is_label = |label: &&str| {
        !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    let is_name = labels.len() >= 2
        && raw.len() <= 253
        && labels.iter().all(is_label)
        && labels.last().is_some_and(|last| last.len() >= 2 && last.bytes().any(|b| b.is_ascii_alphabetic()));
    let too_wide = [SHARED_PLACES, PUBLIC_ENDINGS].concat().iter().any(|place| within(place, raw));
    (is_name && !too_wide).then(|| raw.to_string())
}

/// One saved setting. A list entry has a name, and a number has none.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MonitoringSetting {
    pub kind: SettingKind,
    pub name: String,
    pub amount: Option<u64>,
}

impl MonitoringSetting {
    /// The setting in its stored form, or `None` when it cannot be used. Core reads the rows with the
    /// same check, so a row that was changed in the database by hand never widens the monitoring policy.
    #[must_use]
    pub fn new(kind: SettingKind, name: &str, amount: Option<u64>) -> Option<Self> {
        let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
        let is_plain = !name.is_empty() && name.len() <= 200 && !name.contains('*') && !name.chars().any(char::is_control);
        match kind.shape() {
            Shape::Number { min, max } => {
                let amount = amount.filter(|n| (min..=max).contains(n))?;
                let fits = kind != SettingKind::WorkHours || work_hours(amount).is_some();
                (fits && name.is_empty()).then_some(Self { kind, name, amount: Some(amount) })
            }
            Shape::NamesWithLimit { max } => {
                let amount = amount.filter(|n| (1..=max).contains(n))?;
                is_plain.then_some(Self { kind, name, amount: Some(amount) })
            }
            Shape::Names => {
                let name = match kind {
                    SettingKind::EgressAddress => egress_address(&name)?,
                    SettingKind::EmergencyAccount => {
                        let (user, domain) = name.split_once('@')?;
                        (is_plain && !user.is_empty() && domain.contains('.') && !name.contains(char::is_whitespace)).then_some(name)?
                    }
                    _ => is_plain.then_some(name)?,
                };
                Some(Self { kind, name, amount: None })
            }
        }
    }

    /// Reads one stored row.
    #[must_use]
    pub fn from_row(kind: &str, name: &str, amount: Option<&str>) -> Option<Self> {
        Self::new(SettingKind::parse(kind)?, name, amount.and_then(|n| n.parse().ok()))
    }

    fn row(&self) -> String {
        format!("{}:{}", self.kind.as_str(), self.name)
    }
}

/// The statement that saves or removes `items`, records each real change with the value before it, and
/// notes that a person went through `group`. The answer has one row with the number of changed entries.
#[must_use]
pub fn save_monitoring_settings_sql(group: &str, items: &[MonitoringSetting], keep: bool, by: SwitchedBy<'_>) -> String {
    let actor_name = by.name.map(str::trim).filter(|name| !name.is_empty());
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=this JSON text goes through pg_quote_literal below
    let actor = json!({ "schema_version": "1.0.0", "actor_id": by.id, "actor_name": actor_name });
    let actor = pg_quote_literal(&actor.to_string());
    let prefix = pg_quote_literal(MONITORING_SETTING_KEY_PREFIX);
    let change_prefix = pg_quote_literal(MONITORING_CHANGE_KEY_PREFIX);
    let review_key = pg_quote_literal(&format!("{MONITORING_REVIEW_KEY_PREFIX}{group}"));
    let group = pg_quote_literal(group);
    let asked: Vec<String> = items
        .iter()
        .map(|item| {
            format!(
                "({}, {}, {}, {}::bigint)",
                pg_quote_literal(&item.row()),
                pg_quote_literal(item.kind.as_str()),
                pg_quote_literal(&item.name),
                item.amount.map_or_else(|| String::from("NULL"), |n| n.to_string())
            )
        })
        .collect();
    // A person who says that the list stays empty also leaves a record.
    let none = asked.is_empty();
    let asked = if none {
        String::from("SELECT ''::text, ''::text, ''::text, NULL::bigint WHERE false")
    } else {
        format!("VALUES {}", asked.join(", "))
    };
    let now_ms = "jsonb_build_object('at_ms', (extract(epoch FROM clock_timestamp()) * 1000)::bigint)";
    let entry = "jsonb_build_object('kind', kind, 'name', name, 'amount', amount)";
    let changed = if keep {
        format!(
            "INSERT INTO state_kv (key, value, updated_at) \
             SELECT {prefix} || item, {actor}::jsonb || {now_ms} || {entry}, NOW() FROM asked \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW() \
             WHERE state_kv.value->'amount' IS DISTINCT FROM EXCLUDED.value->'amount' RETURNING key"
        )
    } else {
        format!("DELETE FROM state_kv WHERE key IN (SELECT {prefix} || item FROM asked) RETURNING key")
    };
    // The lock makes two people who save at the same moment wait for each other.
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=every text went through pg_quote_literal above, and the numbers are unsigned integers
    format!(
        "SELECT pg_advisory_xact_lock(hashtextextended({prefix}, 0)); \
         WITH asked(item, kind, name, amount) AS ({asked}), \
         before AS (SELECT key, value->'amount' AS amount FROM state_kv WHERE key IN (SELECT {prefix} || item FROM asked)), \
         changed AS ({changed}), \
         recorded AS ( \
             INSERT INTO state_kv (key, value, updated_at) \
             SELECT {change_prefix} || lpad((extract(epoch FROM clock_timestamp()) * 1000000)::bigint::text, 17, '0') || ':' || item, \
                    {actor}::jsonb || {now_ms} || jsonb_build_object('kept', {keep}, 'kind', asked.kind, 'name', asked.name, \
                    'amount', asked.amount, 'amount_before', (SELECT b.amount FROM before b WHERE b.key = {prefix} || item)), NOW() \
             FROM asked JOIN changed ON changed.key = {prefix} || item \
             RETURNING key \
         ), confirmed AS ( \
             INSERT INTO state_kv (key, value, updated_at) \
             SELECT {change_prefix} || lpad((extract(epoch FROM clock_timestamp()) * 1000000)::bigint::text, 17, '0') || ':none:' || {group}, \
                    {actor}::jsonb || {now_ms} || jsonb_build_object('kept', true, 'kind', 'none', 'name', {group}::text), NOW() \
             WHERE {none} RETURNING key \
         ), reviewed AS ( \
             INSERT INTO state_kv (key, value, updated_at) VALUES ({review_key}, {actor}::jsonb || {now_ms}, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW() \
             RETURNING key \
         ) SELECT (SELECT count(*) FROM recorded)::text FROM reviewed"
    )
}

/// Saves that a person starts or has finished a change in Azure. The answer is `1`.
#[must_use]
pub fn azure_setting_change_sql(item: &str, value: &serde_json::Value) -> String {
    let mut value = value.clone();
    value["schema_version"] = json!("1.0.0");
    value["kind"] = json!(item);
    let (prefix, item, value) = (pg_quote_literal(AZURE_CHANGE_KEY_PREFIX), pg_quote_literal(item), pg_quote_literal(&value.to_string()));
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=every text went through pg_quote_literal above
    format!(
        "WITH saved AS (INSERT INTO state_kv (key, value, updated_at) \
         VALUES ({prefix} || lpad((extract(epoch FROM clock_timestamp()) * 1000000)::bigint::text, 17, '0') || ':' || {item}, {value}::jsonb, NOW()) \
         RETURNING key) SELECT count(*)::text FROM saved"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn egress(raw: &str) -> Option<String> {
        MonitoringSetting::new(SettingKind::EgressAddress, raw, None).map(|s| s.name)
    }

    #[test]
    fn an_address_is_kept_and_a_whole_platform_is_refused() {
        assert_eq!(egress(" API.Example.com. ").as_deref(), Some("api.example.com"));
        assert_eq!(egress("203.0.113.9").as_deref(), Some("203.0.113.9/32"));
        assert_eq!(egress("203.0.113.9/24").as_deref(), Some("203.0.113.0/24"));
        assert_eq!(egress("10.1.2.3/8").as_deref(), Some("10.0.0.0/8"));
        assert_eq!(egress("mystore.blob.core.windows.net").as_deref(), Some("mystore.blob.core.windows.net"));
        for bad in ["", "*", "*.example.com", "com", "co.kr", "windows.net", "core.windows.net", "blob.core.windows.net", "azurewebsites.net",
            "azure.com", "microsoft.com", "0.0.0.0/0", "8.0.0.0/8", "10.0.0.0/7", "1.2.3.4/33", "127.0.0.1", "a b.com", "-a.com", "a..com", "1.2.3", "::1"] {
            assert_eq!(egress(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_risky_address_says_why() {
        assert_eq!(egress_caution("203.0.113.9/32"), Some("ip"));
        assert_eq!(egress_caution("other.blob.core.windows.net"), Some("shared"));
        assert_eq!(egress_caution("api.telegram.org"), Some("handover"));
        assert_eq!(egress_caution("notdropbox.com"), None);
        assert_eq!(egress_caution("api.example.com"), None);
    }

    #[test]
    fn a_number_stays_inside_its_limits_and_a_name_belongs_to_a_list() {
        let number = |kind, amount| MonitoringSetting::new(kind, "", Some(amount)).is_some();
        assert!(number(SettingKind::MassDelete, 50) && !number(SettingKind::MassDelete, 100_000));
        assert!(number(SettingKind::WorkHours, 918) && number(SettingKind::WorkHours, 24));
        assert!(!number(SettingKind::WorkHours, 1809) && !number(SettingKind::WorkHours, 925));
        assert!(MonitoringSetting::new(SettingKind::MassDelete, "x", Some(50)).is_none());
        assert!(MonitoringSetting::new(SettingKind::AiModel, "gpt", None).is_none());
        assert!(MonitoringSetting::new(SettingKind::EmergencyAccount, "someone", None).is_none());
        for kind in SettingKind::ALL {
            assert_eq!(SettingKind::parse(kind.as_str()), Some(kind));
        }
    }

    #[test]
    fn every_text_is_quoted_and_an_empty_list_records_only_the_review() {
        let by = SwitchedBy { id: "oid-1", name: Some("o'neil@example.com") };
        let item = MonitoringSetting::new(SettingKind::WebJob, "It's", None).expect("setting");
        let sql = save_monitoring_settings_sql("apps", &[item], true, by);
        assert!(sql.contains("'web_job:it''s'") && sql.contains("o''neil@example.com"), "{sql}");
        let sql = save_monitoring_settings_sql("apps", &[], true, by);
        assert!(sql.contains("WHERE false") && sql.contains("monitoring-setting-review:apps"), "{sql}");
    }
}
