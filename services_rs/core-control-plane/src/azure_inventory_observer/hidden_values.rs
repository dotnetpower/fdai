// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Hides values that can be a secret before a setting of Azure is stored or shown.
//!
//! Azure returns the plain value of an environment variable, and people put passwords there. The
//! names stay, because rules and answers use them. Links are found in the raw answer, in memory.

use super::{json, Value};

/// Stands in for a hidden value. An empty value stays empty, so a missing setting is still visible.
pub(super) const HIDDEN: &str = "[hidden]";

/// Lists of named values that a person fills in.
const NAMED_VALUES: &[&str] =
    &["env", "environmentvariables", "appsettings", "connectionstrings", "secrets", "secureparameters"];
/// Last words of a setting that holds a secret itself. `passwordSecretRef` only names one.
const SECRET_ENDINGS: &[&str] = &[
    "password", "passwd", "pwd", "secret", "apikey", "accesskey", "sharedkey", "accountkey", "primarykey", "secondarykey",
    "privatekey", "connectionstring", "instrumentationkey", "sastoken", "customdata", "userdata",
];
/// Texts that are run as a command.
const COMMANDS: &[&str] = &["args", "command", "commandtoexecute", "script", "scriptcontent", "startupcommand", "appcommandline"];
/// Fields of a named value that say what it is, not what it contains.
const DESCRIBING: &[&str] = &["name", "type", "secretref", "keyvaulturl", "identity", "slotsetting", "secreturi"];

fn holds_secret(key: &str) -> bool {
    SECRET_ENDINGS.iter().any(|end| key.ends_with(end))
}

/// The same settings without the values that can be a secret.
pub(super) fn without_secrets(settings: &Value) -> Value {
    clean("", settings)
}

fn clean(key: &str, value: &Value) -> Value {
    let key = key.to_ascii_lowercase();
    // A tag can be called `env` too, so only a list or a map holds named values.
    let named = NAMED_VALUES.contains(&key.as_str()) && (value.is_array() || value.is_object());
    // `authorization` is a header here. In the activity log it is an object that says who did what.
    if named || holds_secret(&key) || (key == "authorization" && value.is_string()) {
        return hide(value);
    }
    match value {
        Value::Object(fields) => {
            // `{"name": "dbPassword", "value": "…"}`, and a parameter that a template describes.
            let secret_name = fields.get("name").and_then(Value::as_str).is_some_and(|name| holds_secret(&name.to_ascii_lowercase()));
            fields
                .iter()
                .map(|(name, inner)| {
                    let hidden = secret_name && name.eq_ignore_ascii_case("value");
                    (name.clone(), if hidden { hide(inner) } else { clean(name, inner) })
                })
                .collect()
        }
        Value::Array(items) if COMMANDS.contains(&key.as_str()) => command(items),
        Value::Array(items) => items.iter().map(|item| clean("", item)).collect(),
        Value::String(text) if COMMANDS.contains(&key.as_str()) || has_credentials(text) => {
            json!(command_text(text))
        }
        other => other.clone(),
    }
}

/// Every value below, except for the fields that describe it.
fn hide(value: &Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .iter()
            .map(|(name, inner)| {
                let kept = DESCRIBING.contains(&name.to_ascii_lowercase().as_str()) && !inner.is_object();
                (name.clone(), if kept { inner.clone() } else { hide(inner) })
            })
            .collect(),
        Value::Array(items) => items.iter().map(hide).collect(),
        Value::Null => Value::Null,
        Value::String(text) if text.is_empty() => json!(""),
        _ => json!(HIDDEN),
    }
}

/// The parts of a command. The part after `--password` is its value.
fn command(items: &[Value]) -> Value {
    let mut after_flag = false;
    items
        .iter()
        .map(|item| {
            let Some(text) = item.as_str() else { return clean("", item) };
            let hidden = std::mem::replace(&mut after_flag, is_secret_flag(text));
            json!(if hidden { String::from(HIDDEN) } else { command_text(text) })
        })
        .collect()
}

fn is_secret_flag(word: &str) -> bool {
    let low = word.to_ascii_lowercase();
    low.starts_with('-') && !low.contains(['=', ' ']) && (holds_secret(&low.replace(['-', '_'], "")) || low.ends_with("token"))
}

/// The text of a command. It keeps its exact form when nothing in it is a secret.
fn command_text(text: &str) -> String {
    let mut after_flag = false;
    let words: Vec<&str> = text
        .split(' ')
        .map(|word| {
            let hidden = std::mem::replace(&mut after_flag, is_secret_flag(word));
            if hidden && !word.is_empty() { HIDDEN } else { word }
        })
        .collect();
    let text = words.join(" ");
    let cleaned = fdai_http_runtime::service_log::hide_secrets(&text);
    if cleaned.contains(HIDDEN) { cleaned } else { text }
}

/// An address or a connection string that carries its own credentials.
fn has_credentials(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    ["accountkey=", "sharedaccesskey=", "sig=", "password=", "pwd="].iter().any(|mark| low.contains(mark))
        || low.split_once("://").is_some_and(|(_, rest)| rest.split('/').next().is_some_and(|host| host.contains(':') && host.contains('@')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_environment_value_goes_and_its_name_stays() {
        let app = json!({"template": {"containers": [{"name": "web", "image": "shop/web:1", "env": [
            {"name": "DB_PASSWORD", "value": "hunter2"}, {"name": "MODE", "value": "a"},
            {"name": "EMPTY", "value": ""}, {"name": "KEY", "secretRef": "key"}]}]}});
        assert_eq!(
            without_secrets(&app),
            json!({"template": {"containers": [{"name": "web", "image": "shop/web:1", "env": [
                {"name": "DB_PASSWORD", "value": HIDDEN}, {"name": "MODE", "value": HIDDEN},
                {"name": "EMPTY", "value": ""}, {"name": "KEY", "secretRef": "key"}]}]}})
        );
    }

    #[test]
    fn other_resources_lose_their_secrets_too() {
        let group = json!({"containers": [{"properties": {"environmentVariables": [{"name": "A", "value": "hunter2"}, {"name": "B", "secureValue": null}]}}]});
        let site = json!({"siteConfig": {"appSettings": [{"name": "A", "value": "hunter2"}], "connectionStrings": null}});
        let map = json!({"appSettings": {"A": "hunter2"}});
        let vault = json!({"configuration": {"secrets": [{"name": "a", "keyVaultUrl": "https://kv/secrets/a", "value": "hunter2"}]}});
        let gateway = json!({"vpnClientConfiguration": {"radiusServerSecret": "hunter2"}, "osProfile": {"customData": "hunter2"}});
        let task = json!({"step": {"arguments": [{"name": "dbPassword", "value": "hunter2"}, {"name": "tag", "value": "1"}]}});
        let hook = json!({"endpointUrl": "https://user:hunter2@example.com/hook"});
        for settings in [group, site, map, vault, gateway, task, hook] {
            let text = without_secrets(&settings).to_string();
            assert!(!text.contains("hunter2") && text.contains(HIDDEN), "{text}");
        }
        let kept = without_secrets(&json!({"arguments": [{"name": "tag", "value": "1"}], "secrets": [{"name": "a", "keyVaultUrl": "https://kv/secrets/a"}]}));
        assert_eq!(kept, json!({"arguments": [{"name": "tag", "value": "1"}], "secrets": [{"name": "a", "keyVaultUrl": "https://kv/secrets/a"}]}));
    }

    #[test]
    fn a_command_keeps_everything_except_its_secrets() {
        let run = json!({"command": ["/bin/sh", "-c"], "args": ["--password", "hunter2", "--port", "80", "--token=hunter2"],
            "commandToExecute": "setup.sh  --admin-password hunter2 --mode a"});
        let clean = without_secrets(&run);
        assert!(!clean.to_string().contains("hunter2"), "{clean}");
        assert_eq!(clean["command"], run["command"]);
        assert_eq!(clean["args"][3], "80");
        assert!(clean["commandToExecute"].as_str().is_some_and(|text| text.starts_with("setup.sh") && text.ends_with("--mode a")));
        let plain = json!({"commandToExecute": "echo 1  &&\n echo 2"});
        assert_eq!(without_secrets(&plain), plain);
    }

    #[test]
    fn settings_that_only_sound_like_a_secret_stay() {
        let settings = json!({
            "linuxConfiguration": {"disablePasswordAuthentication": true}, "authConfig": {"passwordAuth": "Enabled"},
            "allowSharedKeyAccess": false, "registries": [{"passwordSecretRef": "pw", "username": "u"}],
            "vaultUri": "https://kv.example.com/", "certificatePassword": null, "disableLocalAuth": true,
            "description": "Allows a user to read the password of an account", "tags": {"env": "test"}
        });
        assert_eq!(without_secrets(&settings), settings);
        let event = json!({"authorization": {"action": "microsoft.app/containerapps/write", "scope": "/subscriptions/s"}});
        assert_eq!(without_secrets(&event), event);
    }
}
