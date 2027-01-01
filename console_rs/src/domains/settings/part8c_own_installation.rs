// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which installation this Console belongs to, so that the setup screen shows its identities and not those of another.

use super::part8_deployment_identities::{installation_of, LiveRbacSnapshot};
use serde_json::{json, Value};

/// The client ID of the managed identity that this Console runs with. Empty without one.
fn own_client_id() -> String {
    ["AZURE_CLIENT_ID", "FDAI_AZURE_CLIENT_ID"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

/// How this Console signs in to Azure, and the resource group that holds the identities of its own
/// installation. A tenant can hold several installations, so the group comes from the identity in use.
pub(super) fn own_installation(snapshot: &LiveRbacSnapshot) -> Value {
    place_of(snapshot, super::part15_log_setup::uses_cli_sign_in(), &own_client_id())
}

fn place_of(snapshot: &LiveRbacSnapshot, cli_sign_in: bool, client_id: &str) -> Value {
    let place = snapshot
        .identities
        .iter()
        .filter(|_| !cli_sign_in && !client_id.is_empty())
        .find(|mi| mi.client_id.eq_ignore_ascii_case(client_id))
        .map(installation_of);
    json!({ "sign_in": if cli_sign_in { "azure_cli" } else { "managed_identity" }, "place": place })
}

#[cfg(test)]
mod tests {
    use super::super::part8_deployment_identities::ObservedManagedIdentity;
    use super::*;

    #[test]
    fn the_own_installation_comes_from_the_identity_in_use() {
        let identity = |group: &str, client: &str| ObservedManagedIdentity {
            resource_id: format!("/subscriptions/s/resourceGroups/{group}/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id"),
            client_id: client.into(),
            ..Default::default()
        };
        let snapshot = LiveRbacSnapshot { identities: vec![identity("rg-a", "aaaa"), identity("rg-b", "bbbb")], ..Default::default() };
        let own = place_of(&snapshot, false, "BBBB");
        assert_eq!(own, json!({ "sign_in": "managed_identity", "place": "/subscriptions/s/resourcegroups/rg-b" }));
        // An unknown identity names no installation, and neither does the sign-in of a computer.
        assert_eq!(place_of(&snapshot, false, "cccc")["place"], Value::Null);
        assert_eq!(place_of(&snapshot, false, "")["place"], Value::Null);
        assert_eq!(place_of(&snapshot, true, "bbbb"), json!({ "sign_in": "azure_cli", "place": null }));
    }
}
