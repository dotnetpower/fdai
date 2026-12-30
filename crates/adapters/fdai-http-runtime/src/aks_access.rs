// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How a service of FDAI finds the interface of an AKS cluster and signs in there with Entra.
//!
//! Only clusters with Entra sign-in are entered. Their access file holds an address and a certificate, but
//! no password. The certificate or token that other clusters put into it would open the cluster as an
//! administrator, so that file is never asked for.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;

/// The application of AKS in Entra. It is the same in every tenant.
pub const AUDIENCE: &str = "6dae42f8-4368-4678-94ff-3960e28e3630";
/// Behind the Azure path of a cluster. Azure answers a POST to it with the access file.
pub const ACCESS_FILE: &str = "/listClusterUserCredential?api-version=2024-05-01";
/// Behind the Azure path of a cluster, to read what [`why_closed`] needs.
pub const CLUSTER: &str = "?api-version=2024-05-01";

/// Address and certificate of an access file. Nothing else of it is looked at.
fn address_and_certificate(file: &str) -> Option<(String, Vec<u8>)> {
    let field = |key: &str| {
        let lines = file.lines().map(|line| line.trim().trim_start_matches("- "));
        lines.filter_map(|line| line.strip_prefix(key)).next().map(|v| v.trim().trim_matches('"').to_string())
    };
    let server = field("server:")?;
    let rest = server.strip_prefix("https://")?.trim_end_matches('/');
    let (host, port) = rest.split_once(':').unwrap_or((rest, "443"));
    // The token goes only to a cluster of Azure.
    let of_azure = [".azmk8s.io", ".azmk8s.us", ".azmk8s.cn"].iter().any(|end| host.ends_with(end));
    if !of_azure || !host.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) || port != "443" {
        return None;
    }
    Some((format!("https://{host}:443"), STANDARD.decode(field("certificate-authority-data:")?).ok()?))
}

/// Address and certificate from the answer of Azure to a request for the access file.
#[must_use]
pub fn access_of(answer: &Value) -> Option<(String, Vec<u8>)> {
    let file = STANDARD.decode(answer.pointer("/kubeconfigs/0/value")?.as_str()?).ok()?;
    address_and_certificate(&String::from_utf8(file).ok()?)
}

/// Why nobody enters the cluster, from what Azure says about it.
#[must_use]
pub fn why_closed(cluster: &Value) -> Option<&'static str> {
    let properties = &cluster["properties"];
    if properties["powerState"]["code"].as_str().is_some_and(|power| power.eq_ignore_ascii_case("stopped")) {
        return Some("the_cluster_is_stopped");
    }
    (!properties["aadProfile"].is_object()).then_some("the_cluster_has_no_entra_sign_in")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_address_and_the_certificate_of_an_azure_cluster_are_taken() {
        let file = |server: &str| format!("clusters:\n- cluster:\n    certificate-authority-data: Y2E=\n    server: {server}\n  name: a\nusers:\n- user:\n    token: secret\n");
        let answer = json!({"kubeconfigs": [{"value": STANDARD.encode(file("https://a-1.hcp.westus3.azmk8s.io:443"))}]});
        assert_eq!(access_of(&answer), Some((String::from("https://a-1.hcp.westus3.azmk8s.io:443"), b"ca".to_vec())));
        for other in ["https://example.com:443", "http://a.azmk8s.io", "https://a.azmk8s.io.example.com", "https://a@b.azmk8s.io", "https://a.azmk8s.io:8443"] {
            assert_eq!(address_and_certificate(&file(other)), None, "{other}");
        }
    }

    #[test]
    fn a_cluster_whose_file_holds_a_password_is_not_entered() {
        assert_eq!(why_closed(&json!({"properties": {}})), Some("the_cluster_has_no_entra_sign_in"));
        assert_eq!(why_closed(&json!({"properties": {"aadProfile": {}}})), None);
        assert_eq!(why_closed(&json!({"properties": {"aadProfile": {}, "powerState": {"code": "Stopped"}}})), Some("the_cluster_is_stopped"));
    }
}
