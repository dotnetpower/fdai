// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::unwrap_used)]
use super::*;

const SUB: &str = "11111111-1111-1111-1111-111111111111";

fn sel(database: &str) -> BootstrapMatrixSelection {
    BootstrapMatrixSelection {
        runtime_platform: String::from("container-apps"),
        database_placement: database.to_string(),
        deployment_mode: String::from("test"),
        region: String::from("koreacentral"),
    }
}

fn org_rules() -> NamingConvention {
    NamingConvention { mode: String::from("custom"), org_code: String::from("acme"), ..NamingConvention::default() }
}

fn session() -> BootstrapSessionState {
    let mut s = super::super::new_bootstrap_session(super::super::BootstrapDefaults::from_env());
    s.naming = org_rules();
    s.resource_group = Some(String::from("rg-acme-fdai"));
    s.vnet_name = Some(String::from("vnet-acme-fdai"));
    s
}

#[test]
fn each_target_keeps_its_own_names() {
    let mut s = session();
    s.select_install_target("lifecycle-hub");
    assert!(s.resource_group.is_none() && s.vnet_name.is_none() && !s.naming.is_custom_active());
    assert_eq!(s.other_target_names.to_json()["resource_group"], "rg-acme-fdai");
    s.resource_group = Some(String::from("rg-ops-hub"));
    s.select_install_target("lifecycle-hub");
    assert_eq!(s.resource_group.as_deref(), Some("rg-ops-hub"), "the same target changes nothing");
    s.select_install_target("console");
    assert_eq!((s.resource_group.as_deref(), s.vnet_name.as_deref()), (Some("rg-acme-fdai"), Some("vnet-acme-fdai")));
    assert_eq!(s.naming, org_rules());
    s.select_install_target("lifecycle-hub");
    assert_eq!(s.resource_group.as_deref(), Some("rg-ops-hub"));
}

#[test]
fn the_hub_shares_no_name_with_fdai() {
    for database in ["postgres-aca", "postgres-flex"] {
        for rules in [NamingConvention::default(), org_rules()] {
            let mut s = session();
            s.naming = rules;
            s.network_access_mode = String::from("private-backends");
            let fdai = s.planned_resources(&sel(database), Some(SUB));
            s.select_install_target("lifecycle-hub");
            let hub = s.planned_resources(&sel(database), Some(SUB));
            assert!(hub.len() >= 9 && hub.iter().all(|r| r.valid), "{hub:?}");
            for row in &hub {
                assert!(!fdai.iter().any(|f| f.name.eq_ignore_ascii_case(&row.name)), "{} is a name of FDAI", row.name);
            }
        }
    }
}

#[test]
fn entered_names_and_retained_rules_count() {
    let plan = |naming: &NamingConvention| {
        planned_resources_for(
            "lifecycle-hub", &sel("postgres-flex"), Some(SUB), Some("rg-ops"), Some("vnet-ops"), None, "full-private", naming, Some("ca-ops"),
        )
    };
    let rows = plan(&NamingConvention::default());
    let row = |key: &str| rows.iter().find(|r| r.key == key).map(|r| (r.name.as_str(), r.source.as_str()));
    assert_eq!(row("resource_group"), Some(("rg-ops", "override")));
    assert_eq!(row("vnet"), Some(("vnet-ops", "override")));
    assert_eq!(row("ca_hub"), Some(("ca-ops", "override")));
    // A plan of an older Hub that carries naming rules can still continue with its names.
    assert!(plan(&org_rules()).iter().any(|r| r.key == "postgres" && r.name.contains("acme")));
}

/// The deploy script names the resources itself, so the names that the wizard shows must be the same.
#[test]
fn shown_names_are_the_names_of_the_deploy_script() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/deployment/azure/deploy-lifecycle-hub-azure.sh");
    for (database, placement, region) in [("managed", "postgres-flex", "koreacentral"), ("self-hosted", "postgres-aca", "swedencentral")] {
        let out = std::process::Command::new("bash")
            .args([script, "--subscription", SUB, "--region", region, "--database", database, "--dry-run"])
            .args(["--network-mode", "private-backends", "--egress-mode", "nat"])
            // With an image, the dry run asks no registry and no Azure.
            .args(["--hub-image", &format!("reg.example.com/fdai-lifecycle-hub@sha256:{}", "a".repeat(64))])
            .env("FDAI_SKIP_PLAN_CHECK", "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        let mut sel = sel(placement);
        sel.region = region.to_string();
        for row in planned_resources_for("lifecycle-hub", &sel, Some(SUB), None, None, None, "private-backends", &NamingConvention::default(), None) {
            // The script does not print the names of the subnets.
            if row.category != "subnet" {
                assert!(text.contains(&row.name), "{} {} is not in: {text}", row.key, row.name);
            }
        }
    }
}

#[test]
fn the_shown_hub_command_has_the_network_options_of_the_executed_one() {
    let mut s = super::super::new_bootstrap_session(super::super::BootstrapDefaults::public_network());
    s.select_install_target("lifecycle-hub");
    s.network_access_mode = String::from("private-backends");
    s.vnet_cidr = Some(String::from("10.9.8.0/24"));
    s.private_dns_mode = String::from("existing");
    s.private_dns_resource_group = Some(String::from("rg-dns(hub)"));
    s.egress = crate::hub_bootstrap_egress::EgressProfile::parse(Some("nat"), None, None).unwrap();
    s.hub_entra_tenant_id = Some(String::from(SUB));
    s.hub_entra_client_id = Some(String::from(SUB));
    s.hub_entra_operator_ids = Some(String::from(SUB));
    let shown = super::super::always_on::cli_suffix(&s, Some("vnet-ops"), &[]);
    assert_eq!(
        shown,
        format!(" --vnet-name vnet-ops --vnet-cidr 10.9.8.0/24 --network-mode private-backends --private-dns-mode existing --private-dns-rg \"rg-dns(hub)\" --egress-mode nat --entra-operator-ids {SUB}")
    );
}
