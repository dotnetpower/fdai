// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The collected settings of one resource as short lines.

use super::*;

/// Keys that say nothing to an operator, or that must not leave the inventory.
fn skipped(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    matches!(
        k.as_str(),
        "id" | "etag" | "resourceguid" | "guid" | "parent_id" | "vmid" | "region" | "subscriptionid"
            | "resourcegroup" | "resource_group" | "providertype" | "ipconfigurations" | "extended"
            | "security_rules" | "inbound_security_rules" | "outbound_security_rules"
    ) || ["secret", "password", "keydata", "publickey", "connectionstring", "token", "accesskey",
          "sharedkey", "customdata", "userdata", "certificate"]
        .iter()
        .any(|s| k.contains(s))
}

/// `allowSharedKeyAccess: false` says whether a key works. It is no key.
fn hidden(key: &str, value: &Value) -> bool {
    skipped(key) && !value.is_boolean()
}

/// What Azure does when a setting was never set. Azure then returns no value, so the collected settings hold
/// none either. A setting that only this kind of resource has shows that its settings were collected.
fn unset_means(properties: &Value, name: &str) -> Option<String> {
    let settings = properties.pointer("/properties/properties")?;
    let (kind, meaning) = match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "allowsharedkeyaccess" => ("primaryEndpoints", "allowed"),
        "enablepurgeprotection" => ("vaultUri", "off"),
        "requireinfrastructureencryption" | "infrastructureencryption" => ("primaryEndpoints", "off, and it can only be turned on when an account is created"),
        _ => return None,
    };
    settings.get(kind)?;
    Some(format!("{name}=never set, so the default of Azure holds: {meaning}"))
}

fn leaf(value: &str) -> &str {
    if value.starts_with("/subscriptions/") || value.starts_with("scope-") {
        value.rsplit('/').next().unwrap_or(value)
    } else {
        value
    }
}

/// `true` for a value without content.
fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(items) => items.iter().all(blank),
        Value::Object(map) => map.iter().all(|(k, v)| (hidden(k, v) && k != "id") || blank(v)),
        _ => false,
    }
}

/// An object as `a=1, b=2`. A reference to another resource becomes the name of that resource.
fn inline(value: &Value) -> String {
    match value {
        Value::String(s) => leaf(s.trim()).to_string(),
        Value::Array(items) => items
            .iter()
            .filter(|v| !blank(v))
            .map(|v| match v {
                Value::Object(_) => format!("({})", inline(v)),
                _ => inline(v),
            })
            .collect::<Vec<_>>()
            .join("; "),
        Value::Object(map) => {
            let content: Vec<(&String, &Value)> =
                map.iter().filter(|(k, v)| !hidden(k, v) && !blank(v)).collect();
            if content.is_empty() {
                return map.get("id").and_then(Value::as_str).map(|s| leaf(s).to_string()).unwrap_or_default();
            }
            content
                .into_iter()
                // The type of a part is the name of its Azure type. Other types, such as the one of an encryption, say something.
                .filter(|(k, v)| k.as_str() != "provisioningState" && !(k.as_str() == "type" && v.as_str().is_some_and(|kind| kind.contains('/'))))
                .map(|(k, v)| match (k.as_str(), v) {
                    ("properties", Value::Object(_)) => inline(v),
                    _ => format!("{k}={}", inline(v)),
                })
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        }
        other => other.to_string(),
    }
}

/// Every setting, with a list of objects written one entry per line and its exact length.
pub(super) fn setting_lines(properties: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let levels = [
        properties.pointer("/properties/properties"),
        properties.pointer("/properties/sku").map(|_| properties.get("properties").unwrap_or(properties)),
        properties.get("properties"),
    ];
    for level in levels.into_iter().flatten() {
        let Some(map) = level.as_object() else { continue };
        for (key, value) in map {
            if key == "properties" || matches!(key.as_str(), "name" | "location" | "type" | "state" | "status")
                || hidden(key, value) || seen.contains(key)
            {
                continue;
            }
            seen.push(key.clone());
            match value {
                Value::Array(items) if items.is_empty() => out.push(format!("  {key}: none (0)")),
                Value::Array(items) if items.iter().any(Value::is_object) => {
                    out.push(format!("  {key}: {} entries", items.len()));
                    out.extend(items.iter().map(|item| format!("    - {}", inline(item))));
                }
                _ if blank(value) => {}
                _ => out.push(format!("  {key}: {}", inline(value))),
            }
        }
    }
    for name in ["allowSharedKeyAccess", "enablePurgeProtection", "requireInfrastructureEncryption"] {
        // It can also stand inside a block, such as encryption.
        if !seen.iter().any(|key| key == name) && !out.iter().any(|line| line.contains(name)) {
            out.extend(unset_means(properties, name).map(|line| format!("  {line}")));
        }
    }
    out
}

/// The values of the asked settings, wherever they stand in the resource. A setting is asked by its name
/// or by the end of its path (`networkAcls.defaultAction`). One that is not there is left out, unless
/// Azure documents what that means.
pub(super) fn asked_settings(properties: &Value, asked: &[String]) -> Vec<String> {
    fn walk<'a>(value: &'a Value, path: &[String], out: &mut Option<&'a Value>) {
        let Some(map) = value.as_object() else { return };
        for (key, inner) in map.iter().filter(|(key, value)| !hidden(key, value)) {
            if out.is_some() {
                return;
            }
            if key.eq_ignore_ascii_case(&path[0]) {
                let found = path[1..].iter().try_fold(inner, |at, part| {
                    at.as_object()?.iter().find(|(k, v)| k.eq_ignore_ascii_case(part) && !hidden(k, v)).map(|(_, v)| v)
                });
                if let Some(found) = found.filter(|v| !v.is_null()) {
                    *out = Some(found);
                    return;
                }
            }
            walk(inner, path, out);
        }
    }
    asked
        .iter()
        .filter_map(|name| {
            let path: Vec<String> = name.trim_start_matches("properties.").split('.').map(String::from).collect();
            let mut found = None;
            walk(properties, &path, &mut found);
            let Some(value) = found else { return unset_means(properties, name) };
            if path.last().is_some_and(|last| last.eq_ignore_ascii_case("defaultSecurityRules")) {
                // They are the same six rules in every group and would crowd out the rules that people made.
                return Some(format!("{name}=the defaults of Azure (inbound only from the virtual network and the load balancer, all else denied)"));
            }
            let value = if blank(value) { String::from("none") } else { inline(value) };
            let shown: String = value.chars().take(1_500).collect();
            let cut = if shown.len() < value.len() { " ... (cut, more entries exist)" } else { "" };
            // The whole block was asked, and Azure leaves out of it what was never turned on.
            let unset = if path.last().is_some_and(|last| last.eq_ignore_ascii_case("encryption")) && !value.contains("requireInfrastructureEncryption") {
                unset_means(properties, "requireInfrastructureEncryption").map(|line| format!(", {line}")).unwrap_or_default()
            } else {
                String::new()
            };
            Some(format!("{name}={shown}{cut}{unset}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_asked_setting_is_found_by_its_name_and_never_a_secret() {
        let vault = json!({"name": "kv-a", "properties": {"properties": {
            "publicNetworkAccess": "Disabled", "networkAcls": {"defaultAction": "Deny", "ipRules": []},
            "adminPassword": "x", "enabled": false}}});
        let ask = |names: &[&str]| asked_settings(&vault, &names.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(
            ask(&["properties.publicnetworkaccess", "networkAcls.defaultAction", "ipRules", "enabled"]),
            ["properties.publicnetworkaccess=Disabled", "networkAcls.defaultAction=Deny", "ipRules=none", "enabled=false"]
        );
        assert!(ask(&["adminPassword", "minimumTlsVersion", "networkAcls.bypass"]).is_empty());
    }

    #[test]
    fn the_kind_of_an_encryption_is_shown_and_the_azure_type_of_a_part_is_not() {
        let disk = json!({"properties": {"properties": {"encryption": {"type": "EncryptionAtRestWithPlatformKey"},
            "subnet": {"name": "a", "type": "Microsoft.Network/virtualNetworks/subnets"}}}});
        assert_eq!(asked_settings(&disk, &[String::from("encryption"), String::from("subnet")]), ["encryption=type=EncryptionAtRestWithPlatformKey", "subnet=name=a"]);
    }

    #[test]
    fn a_switch_for_keys_is_shown_and_an_unset_one_has_its_default() {
        let ask = |settings: Value, name: &str| asked_settings(&json!({"properties": {"properties": settings}}), &[name.to_string()]);
        assert_eq!(ask(json!({"allowSharedKeyAccess": false}), "allowSharedKeyAccess"), ["allowSharedKeyAccess=false"]);
        assert_eq!(ask(json!({"primaryEndpoints": {}}), "allowSharedKeyAccess"), ["allowSharedKeyAccess=never set, so the default of Azure holds: allowed"]);
        assert_eq!(ask(json!({"vaultUri": "v"}), "properties.enablePurgeProtection"), ["properties.enablePurgeProtection=never set, so the default of Azure holds: off"]);
        assert!(ask(json!({"primaryEndpoints": {}, "encryption": {}}), "encryption.requireInfrastructureEncryption")[0].contains("off, and it can only"));
        assert!(ask(json!({"primaryEndpoints": {}}), "infrastructureEncryption")[0].contains("only be turned on when"));
        assert!(ask(json!({"primaryEndpoints": {}, "encryption": {"keySource": "Microsoft.Storage"}}), "encryption")[0].contains("requireInfrastructureEncryption=never set"));
        assert!(!ask(json!({"primaryEndpoints": {}, "encryption": {"requireInfrastructureEncryption": true}}), "encryption")[0].contains("never set"));
        let shown = |settings: Value| setting_lines(&json!({"properties": {"properties": settings}})).iter().any(|l| l.contains("requireInfrastructureEncryption=never set"));
        assert!(shown(json!({"primaryEndpoints": {"blob": "b"}, "encryption": {"keySource": "Microsoft.Storage"}})));
        assert!(!shown(json!({"primaryEndpoints": {"blob": "b"}, "encryption": {"requireInfrastructureEncryption": true}})));
        // Nothing was collected, so nothing is known.
        assert!(ask(json!({}), "enablePurgeProtection").is_empty());
        assert!(ask(json!({"sharedKey": "abc", "primaryEndpoints": {}}), "sharedKey").is_empty());
        let lines = setting_lines(&json!({"properties": {"properties": {"vaultUri": "v", "allowSharedKeyAccess": true}}}));
        assert!(lines.contains(&String::from("  allowSharedKeyAccess: true")) && lines.iter().any(|l| l.contains("enablePurgeProtection=never set")), "{lines:?}");
    }

    #[test]
    fn settings_keep_rules_and_drop_secrets() {
        let lines = setting_lines(&json!({"name": "nsg-a", "properties": {
            "tags": {"env": "test"},
            "properties": {
                "adminPassword": "x", "virtualNetworkPeerings": [],
                "securityRules": [{"id": "/subscriptions/s/rules/ssh", "name": "ssh", "etag": "W/1",
                    "properties": {"access": "Allow", "priority": 100, "destinationPortRange": "22",
                        "sourceAddressPrefixes": [], "provisioningState": "Succeeded"}}],
                "networkInterfaces": [{"id": "/subscriptions/s/nics/NIC-1"}],
                "osProfile": {"linuxConfiguration": {"ssh": {"publicKeys": [{"keyData": "ssh-rsa AAA"}]}}}
            }}}));
        let text = lines.join("\n");
        assert!(text.contains("securityRules: 1 entries"), "{text}");
        assert!(text.contains("access=Allow") && text.contains("priority=100"), "{text}");
        assert!(text.contains("name=ssh") && text.contains("destinationPortRange=22"), "{text}");
        assert!(text.contains("- NIC-1"), "a reference shows the name: {text}");
        assert!(text.contains("virtualNetworkPeerings: none (0)"), "{text}");
        assert!(!text.contains("ssh-rsa") && !text.to_lowercase().contains("password"), "{text}");
    }
}
