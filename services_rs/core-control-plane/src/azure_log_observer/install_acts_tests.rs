// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::super::install_roles::tests::{installation, INSTALLER, SUB};
use super::*;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::serde_json::{json, Value};

const STRANGER: &str = "00000000-0000-0000-0000-0000000000e1";
const ACCOUNT: &str = "/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/oai-fdai";
const MODEL: &str = "/resourceGroups/rg-fdai/providers/Microsoft.CognitiveServices/accounts/oai-fdai/deployments/fdai-t1";
const KEYS: &str = "/resourceGroups/rg-fdai/providers/Microsoft.OperationalInsights/workspaces/log-fdai";
const PEER: &str = "/resourceGroups/rg-net/providers/Microsoft.Network/virtualNetworks/vnet-hub/virtualNetworkPeerings/peer-fdai";

fn at(second: usize) -> String {
    format!("2026-12-30T10:{:02}:{:02}.1234567Z", 10 + second / 60, second % 60)
}

fn seconds(second: usize) -> i64 {
    parse_iso8601_utc_ms(&at(second)).unwrap_or_default() / 1_000
}

/// Status, second, account and correlation of one record.
type Step = (&'static str, usize, &'static str, &'static str);

const GOOD: [Step; 3] = [("Started", 30, INSTALLER, "c1"), ("Accepted", 31, INSTALLER, "c1"), ("Succeeded", 80, INSTALLER, "c1")];

fn records(operation: &str, path: &str, steps: &[Step]) -> Vec<InstallRecord> {
    let one = |(status, second, by, correlation): &Step| -> Option<InstallRecord> {
        let event: Value = json!({
            "eventDataId": format!("e{second}-{status}"), "correlationId": correlation, "operationName": { "value": operation },
            "status": { "value": status }, "eventTimestamp": at(*second), "resourceId": format!("/subscriptions/{SUB}{path}"),
            "claims": { "http://schemas.microsoft.com/identity/claims/objectidentifier": by }
        });
        InstallRecord::read(&event).map(|record| *record)
    };
    steps.iter().filter_map(one).collect()
}

fn confirmed(setting: &str, records: &[InstallRecord]) -> Vec<Own> {
    let mut installation = installation();
    installation.declared = Declared::read(setting);
    installation.confirm(&records.iter().collect::<Vec<_>>()).into_iter().map(|done| done.own).collect()
}

fn note(act: &str, path: &str) -> String {
    format!("{act}@{}-{}@/subscriptions/{SUB}{path}", seconds(29), seconds(82))
}

#[test]
fn an_act_that_the_installer_wrote_down_and_azure_shows_once_is_its_own() {
    for (act, operation, path) in [
        ("ai-account", "Microsoft.CognitiveServices/accounts/write", ACCOUNT),
        ("ai-model", "Microsoft.CognitiveServices/accounts/deployments/write", MODEL),
        ("log-key", "Microsoft.OperationalInsights/workspaces/sharedKeys/action", KEYS),
        ("peering", "Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write", PEER),
    ] {
        let found = records(operation, path, &GOOD);
        assert_eq!(confirmed(&format!("x@1-2@y,{}", note(act, path)), &found), [Own::Act(act)]);
        assert_eq!(confirmed("", &found), [], "nothing is known without the note of the installer");
        // The same act on the next day, long after the installer finished.
        let later: Vec<InstallRecord> = found.iter().cloned().map(|mut one| { one.at_ms += 86_400_000; one }).collect();
        assert_eq!(confirmed(&note(act, path), &later), []);
        assert_eq!(confirmed(&note(act, path), &[found, later].concat()), [Own::Act(act)], "only the later one stays critical");
    }
}

#[test]
fn whatever_differs_from_the_note_stays_critical() {
    let operation = "Microsoft.CognitiveServices/accounts/write";
    let told = |setting: &str, steps: &[Step]| confirmed(setting, &records(operation, ACCOUNT, steps));
    let good = note("ai-account", ACCOUNT);
    let with = |more: &[Step]| [&GOOD[..], more].concat();
    let other = |steps: [Step; 2]| steps.to_vec();
    let cases: Vec<(&str, String, Vec<Step>)> = vec![
        ("another person", good.clone(), GOOD.iter().map(|s| (s.0, s.1, STRANGER, s.3)).collect()),
        ("no person", good.clone(), GOOD.iter().map(|s| (s.0, s.1, "", s.3)).collect()),
        ("a stranger at the same time", good.clone(), with(&[("Started", 40, STRANGER, "c2"), ("Succeeded", 41, STRANGER, "c2")])),
        ("the installer twice at that time", good.clone(), with(&[("Started", 40, INSTALLER, "c2"), ("Succeeded", 41, INSTALLER, "c2")])),
        ("only the start of a second act", good.clone(), with(&[("Started", 40, INSTALLER, "c2")])),
        ("a second end", good.clone(), with(&[("Succeeded", 81, INSTALLER, "c1")])),
        ("another status", good.clone(), with(&[("Failed", 79, INSTALLER, "c1")])),
        ("no start", good.clone(), GOOD[1..].to_vec()),
        ("no end", good.clone(), GOOD[..2].to_vec()),
        ("two requests", good.clone(), other([("Started", 30, INSTALLER, "c1"), ("Succeeded", 80, INSTALLER, "c2")])),
        ("no correlation", good.clone(), other([("Started", 30, INSTALLER, ""), ("Succeeded", 80, INSTALLER, "")])),
        ("the end before the start", good.clone(), other([("Started", 80, INSTALLER, "c1"), ("Succeeded", 30, INSTALLER, "c1")])),
        ("before the noted time", good.clone(), GOOD.iter().map(|s| (s.0, s.1 - 25, s.2, s.3)).collect()),
        ("after the noted time", good.clone(), GOOD.iter().map(|s| (s.0, s.1 + 300, s.2, s.3)).collect()),
        ("another resource of FDAI", good.replace("oai-fdai", "oai-fdai2"), GOOD.to_vec()),
        ("another act", note("ai-model", ACCOUNT), GOOD.to_vec()),
        ("an unknown act", note("anything", ACCOUNT), GOOD.to_vec()),
        ("two notes about one resource", format!("{good},{good}"), GOOD.to_vec()),
        ("a day instead of seconds", format!("ai-account@{}-{}@/subscriptions/{SUB}{ACCOUNT}", seconds(0), seconds(0) + 86_400), GOOD.to_vec()),
        ("no time", good.replace('-', "_"), GOOD.to_vec()),
        ("no resource", String::from("ai-account@1-2"), GOOD.to_vec()),
    ];
    assert_eq!(told(&good, &GOOD), [Own::Act("ai-account")]);
    for (name, setting, steps) in cases {
        assert_eq!(told(&setting, &steps), [], "{name}");
    }
}

#[test]
fn an_act_outside_of_fdai_or_of_the_installation_stays_critical() {
    let operation = "Microsoft.CognitiveServices/accounts/write";
    let elsewhere = ACCOUNT.replace("rg-fdai", "rg-shop");
    assert_eq!(confirmed(&note("ai-account", &elsewhere), &records(operation, &elsewhere, &GOOD)), []);
    let network = "/resourceGroups/rg-net/providers/Microsoft.Network/virtualNetworks/vnet-hub";
    let peering = "Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write";
    assert_eq!(confirmed(&note("peering", network), &records(peering, network, &GOOD)), []);
    let mut late = installation();
    late.declared = Declared::read(&note("ai-account", ACCOUNT));
    late.database_since_ms -= 24 * 60 * 60_000;
    let found = records(operation, ACCOUNT, &GOOD);
    assert_eq!(late.confirm(&found.iter().collect::<Vec<_>>()), []);
}
