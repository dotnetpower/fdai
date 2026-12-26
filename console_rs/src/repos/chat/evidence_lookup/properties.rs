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
        Value::Object(map) => map.iter().all(|(k, v)| (skipped(k) && k != "id") || blank(v)),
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
                map.iter().filter(|(k, v)| !skipped(k) && !blank(v)).collect();
            if content.is_empty() {
                return map.get("id").and_then(Value::as_str).map(|s| leaf(s).to_string()).unwrap_or_default();
            }
            content
                .into_iter()
                .filter(|(k, _)| !matches!(k.as_str(), "type" | "provisioningState"))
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
                || skipped(key) || seen.contains(key)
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
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
