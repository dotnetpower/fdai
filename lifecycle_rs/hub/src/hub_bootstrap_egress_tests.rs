// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::hub_bootstrap_naming::{resolve_planned_resources_with_network, NamingConvention};
use crate::hub_bootstrap_whitelist::{build_network_whitelist_manifest_for_cloud, NetworkWhitelistInput};

const HUB_ID: &str = "/subscriptions/22222222-2222-2222-2222-222222222222/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub";
const SPOKE_ID: &str = "/subscriptions/11111111-1111-1111-1111-111111111111/resourceGroups/rg-spoke/providers/Microsoft.Network/virtualNetworks/vnet-spoke";

fn repo_file(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(rel)
}

fn udr() -> EgressProfile {
    EgressProfile::parse(Some("udr"), Some(HUB_ID), Some("10.9.0.4")).unwrap()
}

fn nat() -> EgressProfile {
    EgressProfile::parse(Some("nat"), None, None).unwrap()
}

/// Both sides must refuse the same input. A profile that only the Hub accepts fails after approval.
#[test]
fn option_rules_match_the_deploy_script() {
    let lib = repo_file(NETWORK_EGRESS_LIB_REL);
    let other_type = "/subscriptions/22222222-2222-2222-2222-222222222222/resourceGroups/rg-hub/providers/Microsoft.Network/publicIPAddresses/ip-hub";
    let with_subnet = format!("{HUB_ID}/subnets/default");
    let cases: Vec<(&str, &str, &str, Result<(), &str>)> = vec![
        ("udr", HUB_ID, "10.9.0.4", Ok(())),
        ("nat", "", "", Ok(())),
        ("nat", HUB_ID, "", Ok(())),
        ("", "", "", Ok(())),
        ("udr", "", "10.9.0.4", Err("hub_vnet_id_required")),
        ("udr", HUB_ID, "", Err("egress_next_hop_ip_required")),
        ("udr", HUB_ID, "20.1.2.3", Err("invalid_egress_next_hop_ip")),
        ("udr", HUB_ID, "10.9.0.0/24", Err("invalid_egress_next_hop_ip")),
        ("udr", HUB_ID, "172.32.0.4", Err("invalid_egress_next_hop_ip")),
        ("udr", other_type, "10.9.0.4", Err("invalid_hub_vnet_id")),
        ("udr", &with_subnet, "10.9.0.4", Err("invalid_hub_vnet_id")),
        ("nat", "vnet-hub", "", Err("invalid_hub_vnet_id")),
        ("nat", "", "10.9.0.4", Err("egress_next_hop_requires_udr")),
        ("", HUB_ID, "", Err("egress_mode_required")),
        ("firewall", "", "", Err("invalid_egress_mode")),
    ];
    for (mode, hub, hop, expected) in cases {
        let parsed = EgressProfile::parse(Some(mode), Some(hub), Some(hop)).map(|_| ());
        assert_eq!(parsed, expected, "mode={mode} hub={hub} hop={hop}");
        let script = std::process::Command::new("bash")
            .args(["-c", "source \"$1\"; fdai_net_validate_options private-backends", "_"])
            .arg(&lib)
            .env("FDAI_EGRESS_MODE", mode)
            .env("FDAI_HUB_VNET_ID", hub)
            .env("FDAI_EGRESS_NEXT_HOP_IP", hop)
            .output()
            .unwrap();
        assert_eq!(script.status.success(), expected.is_ok(), "script: mode={mode} hub={hub} hop={hop}");
    }
}

/// The launcher leaves missing `udr` values for Step 2. It still refuses a malformed value, and an
/// incomplete profile never reaches a script.
#[test]
fn launcher_may_leave_udr_values_out_but_scripts_get_none_of_it() {
    let launcher = |hub: Option<&str>, hop: Option<&str>| EgressProfile::parse_launcher(Some("udr"), hub, hop);
    for (hub, hop, code) in [
        (None, None, "hub_vnet_id_required"),
        (None, Some("10.9.0.4"), "hub_vnet_id_required"),
        (Some(HUB_ID), None, "egress_next_hop_ip_required"),
    ] {
        let partial = launcher(hub, hop).unwrap();
        assert_eq!((partial.hub_vnet_id.as_deref(), partial.egress_next_hop_ip.as_deref()), (hub, hop));
        assert_eq!(partial.cli_args("private-backends"), Err(code));
        assert_eq!(partial.cli_suffix("private-backends"), "");
        assert_eq!(EgressProfile::parse(Some("udr"), hub, hop), Err(code));
    }
    assert_eq!(launcher(Some(HUB_ID), Some("10.9.0.4")).unwrap(), udr());
    assert_eq!(launcher(None, Some("20.1.2.3")), Err("invalid_egress_next_hop_ip"));
    assert_eq!(launcher(Some("vnet-hub"), None), Err("invalid_hub_vnet_id"));
    assert_eq!(EgressProfile::parse_launcher(None, Some(HUB_ID), None), Err("egress_mode_required"));
    assert_eq!(EgressProfile::parse_launcher(Some("nat"), None, Some("10.9.0.4")), Err("egress_next_hop_requires_udr"));
}

#[test]
fn peering_names_follow_the_azure_rules_and_reach_the_script() {
    let lib = repo_file(NETWORK_EGRESS_LIB_REL);
    let long = "a".repeat(80);
    let too_long = "a".repeat(81);
    for (name, valid) in [
        ("fdai-vnet_to_hub-vnet", true), ("a", true), ("a_", true), ("a.b-c", true), (long.as_str(), true),
        (too_long.as_str(), false), ("_a", false), ("-a", false), ("a-", false), ("a.", false), ("a b", false), ("a;b", false), ("a\"b", false), ("피어링", false),
    ] {
        assert_eq!(udr().with_peering_names(Some(name), None).is_ok(), valid, "{name}");
        assert_eq!(udr().with_peering_names(None, Some(name)).is_ok(), valid, "{name}");
        let script = std::process::Command::new("bash")
            .args(["-c", "source \"$1\"; fdai_net_is_peering_name \"$2\"", "_"])
            .arg(&lib)
            .arg(name)
            .status()
            .unwrap();
        assert_eq!(script.success(), valid, "script: {name}");
    }
    assert_eq!(udr().with_peering_names(Some("a b"), None), Err("invalid_hub_peering_name"));
    assert_eq!(udr().with_peering_names(None, Some("a b")), Err("invalid_fdai_peering_name"));
    assert_eq!(nat().with_peering_names(Some("a"), None), Err("hub_vnet_id_required"));
    assert_eq!(udr().with_peering_names(Some(" "), Some("")).unwrap(), udr());

    let payload = json!({"egress_mode": "udr", "hub_vnet_id": HUB_ID, "egress_next_hop_ip": "10.9.0.4", "hub_peering_name": "hub_to_fdai", "fdai_peering_name": "fdai_to_hub"});
    let named = EgressProfile::from_payload(payload.as_object().unwrap()).unwrap().unwrap();
    assert!(named.cli_suffix("private-backends").ends_with(" --hub-peering-name hub_to_fdai --fdai-peering-name fdai_to_hub"));
    let mut target = json!({});
    named.insert_into(&mut target);
    assert_eq!(EgressProfile::from_review_target(Some(&target), &EgressProfile::default()), named);
    // A checkpoint from before this field still loads.
    let old: EgressProfile = serde_json::from_value(json!({"egress_mode": "udr", "hub_vnet_id": HUB_ID, "egress_next_hop_ip": "10.9.0.4"})).unwrap();
    assert_eq!(old, udr());
}

#[test]
fn arguments_ingress_and_allowed_cidrs_follow_the_mode() {
    let existing = EgressProfile::parse(Some("existing"), None, None).unwrap();
    assert_eq!(
        udr().cli_args("full-private").unwrap(),
        ["--egress-mode", "udr", "--hub-vnet-id", HUB_ID, "--egress-next-hop-ip", "10.9.0.4"]
    );
    assert!(udr().cli_args("public").unwrap().is_empty());
    assert!(existing.cli_args("private-backends").unwrap().is_empty());
    assert_eq!(nat().cli_suffix("private-backends"), " --egress-mode nat");
    assert!(udr().cli_suffix("private-backends").contains(&format!("\"{HUB_ID}\"")));

    assert!(udr().internal_ingress("private-backends"));
    assert!(!udr().accepts_allowed_cidrs("private-backends"));
    for old in [existing, EgressProfile::default()] {
        assert!(!old.internal_ingress("private-backends"));
        assert!(old.accepts_allowed_cidrs("private-backends"));
        assert!(old.internal_ingress("full-private"));
        assert!(!old.accepts_allowed_cidrs("full-private"));
    }
}

#[test]
fn only_a_finished_udr_probe_is_proof() {
    let line = |id: &str, status: &str| format!("noise {NETWORK_CHECK_PREFIX}{{\"id\":\"{id}\",\"status\":\"{status}\",\"detail\":\"d\"}}\n");
    let checks = |lines: &[(&str, &str)]| parse_network_checks(&lines.iter().map(|(i, s)| line(i, s)).collect::<String>());
    let good = checks(&[("hub-vnet", "pass"), ("appliance-health", "unverified"), ("channel:a", "pass"), ("channel:b", "warn")]);
    assert_eq!(network_test_status(0, &udr(), &good), "pass");
    assert_eq!(network_test_status(0, &nat(), &good), "unverified");
    assert_eq!(network_test_status(1, &udr(), &good), "fail");
    assert_eq!(network_test_status(0, &udr(), &checks(&[("hub-vnet", "pass")])), "unverified");
    assert_eq!(network_test_status(0, &udr(), &[]), "unverified");
    assert_eq!(network_test_status(1, &udr(), &checks(&[("channel-probe", "unverified")])), "unverified");
    assert_eq!(network_test_status(1, &udr(), &checks(&[("channel:a", "fail")])), "fail");

    // A new status word is not a pass, a repeated id keeps the last line, and broken JSON is dropped.
    let odd = checks(&[("x", "ok"), ("y", "fail"), ("y", "pass")]);
    assert_eq!(odd.iter().map(|c| c.status.as_str()).collect::<Vec<_>>(), ["unverified", "pass"]);
    assert!(parse_network_checks("FDAI_NETWORK_CHECK_JSON={broken").is_empty());
}

#[test]
fn gate_accepts_only_a_result_for_the_same_inputs() {
    let egress = udr();
    let base = NetworkTestScope {
        install_target: "console",
        runtime_platform: "container-apps",
        network_access_mode: "private-backends",
        subscription_id: Some("11111111-1111-1111-1111-111111111111"),
        resource_group: "rg-spoke",
        region: "koreacentral",
        vnet_name: None,
        vnet_cidr: None,
        release_hub_url: "https://hub.example.com",
        egress: &egress,
    };
    let print = base.fingerprint();
    let other_hop = EgressProfile::parse(Some("udr"), Some(HUB_ID), Some("10.9.0.5")).unwrap();
    let named = udr().with_peering_names(None, Some("fdai_to_hub")).unwrap();
    let changed = [
        NetworkTestScope { egress: &named, ..base },
        NetworkTestScope { subscription_id: Some("33333333-3333-3333-3333-333333333333"), ..base },
        NetworkTestScope { resource_group: "rg-other", ..base },
        NetworkTestScope { region: "westus3", ..base },
        NetworkTestScope { vnet_cidr: Some("10.20.0.0/24"), ..base },
        NetworkTestScope { runtime_platform: "aks", ..base },
        NetworkTestScope { egress: &other_hop, ..base },
    ];
    let record = |status: &str| NetworkTestRecord {
        fingerprint: print.clone(),
        status: status.to_string(),
        checks: Vec::new(),
        tested_at: String::new(),
        vnet_cidr: None,
        evidence: Vec::new(),
    };
    let gate = |fp: &str, r: Option<&NetworkTestRecord>| network_gate("private-backends", &egress, fp, r);
    assert_eq!(gate(&print, Some(&record("pass"))), Ok(()));
    for scope in changed {
        assert_eq!(gate(&scope.fingerprint(), Some(&record("pass"))), Err("network_unverified_ack_required"));
    }
    assert_eq!(gate(&print, None), Err("network_unverified_ack_required"));
    assert_eq!(gate(&print, Some(&record("fail"))), Err("network_test_failed"));
    assert_eq!(gate(&print, Some(&record("unverified"))), Err("network_unverified_ack_required"));
    assert_eq!(network_gate("private-backends", &nat(), &print, None), Ok(()));
    assert_eq!(network_gate("public", &egress, &print, None), Ok(()));
}

fn manifest(target: &str, runtime: &str, net_mode: &str, egress: &EgressProfile) -> Value {
    let sel = crate::hub_bootstrap::validate_bootstrap_matrix(runtime, "", "production", "koreacentral").unwrap();
    let planned = resolve_planned_resources_with_network(&sel, None, None, None, None, net_mode, &NamingConvention::default());
    let public_cloud = crate::hub_bootstrap_cloud::parse_cloud_show(&json!({
        "name": "AzureCloud",
        "endpoints": {
            "resourceManager": "https://management.azure.com/",
            "microsoftGraphResourceId": "https://graph.microsoft.com/",
            "activeDirectory": "https://login.microsoftonline.com"
        }
    }));
    build_network_whitelist_manifest_for_cloud(
        &NetworkWhitelistInput {
            install_target: target,
            runtime_platform: &sel.runtime_platform,
            database_placement: &sel.database_placement,
            region: "koreacentral",
            resource_group: "rg-spoke",
            network_access_mode: net_mode,
            private_dns_mode: "auto",
            private_dns_rg: None,
            vnet_name: None,
            vnet_cidr: None,
            console_allowed_cidrs: None,
            egress,
            edition: "lite-observe-alert",
            observe: &crate::hub_bootstrap_observe::ObserveProfile::default(),
            release_hub_url: "https://hub.example.com:8443/x",
            hub_app_name: None,
            planned_resources: &planned,
            actuals: None,
        },
        &public_cloud,
    )
}

/// The architecture diagram reads the outbound path, the ingress, and the names from the manifest.
#[test]
fn manifest_describes_the_path_for_the_architecture_diagram() {
    let hub_id = "/subscriptions/00000000-0000-0000-0000-000000000009/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub";
    let udr = EgressProfile::parse(Some("udr"), Some(hub_id), Some("10.0.0.4")).unwrap();
    let nat = EgressProfile::parse(Some("nat"), None, None).unwrap();
    let none = EgressProfile::default();
    for (net_mode, egress, mode, ingress) in [
        ("private-backends", &udr, "udr", "internal"),
        ("private-backends", &nat, "nat", "internal"),
        ("private-backends", &none, "existing", "public"),
        ("public", &none, "default", "public"),
    ] {
        for target in ["console", "lifecycle-hub"] {
            let m = manifest(target, "container-apps", net_mode, egress);
            assert_eq!(m["egress"]["mode"], mode, "{target} {net_mode}");
            assert_eq!(m["console_ingress"], ingress, "{target} {net_mode} {mode}");
            assert_eq!(m["egress"]["next_hop_ip"].as_str(), (mode == "udr").then_some("10.0.0.4"));
        }
    }
    let m = manifest("console", "container-apps", "private-backends", &udr);
    assert_eq!(m["egress"]["hub_vnet_id"], hub_id);
    assert!(m["resource_names"]["ca_console"].as_str().is_some_and(|n| !n.is_empty()));
}

/// The firewall request and the live probe must name the same hosts.
#[test]
fn every_script_channel_is_in_the_whitelist_manifest() {
    let lib = repo_file(NETWORK_EGRESS_LIB_REL);
    for (target, runtime, script_runtime) in [
        ("console", "container-apps", "aca"),
        ("console", "aks", "aks"),
        ("lifecycle-hub", "container-apps", "aca"),
    ] {
        let out = std::process::Command::new("bash")
            .args(["-c", "source \"$1\"; source \"$2\"; t=\"$5\"; shift 2; mapfile -t h < <([[ \"$t\" != lifecycle-hub ]] || fdai_hub_image_hosts \"\"); fdai_net_channels \"$1\" \"$2\" \"${h[@]}\"", "_"])
            .arg(&lib)
            .arg(lib.with_file_name("hub-image.sh"))
            .args([script_runtime, "https://hub.example.com:8443/x", target])
            .env_remove("FDAI_AAD_ENDPOINT")
            .env_remove("FDAI_ARM_ENDPOINT")
            .env_remove("FDAI_GRAPH_ENDPOINT")
            .output()
            .unwrap();
        assert!(out.status.success());
        let script: Vec<(bool, String)> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|l| l.split_once('|').unwrap())
            .map(|(required, host)| (required == "1", host.to_string()))
            .collect();
        assert!(script.len() >= 6, "{script:?}");
        let rust = egress_channels(
            script_runtime == "aks",
            "login.microsoftonline.com",
            "management.azure.com",
            "graph.microsoft.com",
            "hub.example.com",
            if target == "lifecycle-hub" { &HUB_IMAGE_HOSTS } else { &[] },
        );
        assert_eq!(rust, script);
        for mode in ["private-backends", "full-private"] {
            let m = manifest(target, runtime, mode, &udr());
            for (required, host) in &script {
                let id = if *required { "spoke-egress-channels" } else { "spoke-egress-channels-optional" };
                let rule = m["rules"].as_array().unwrap().iter().find(|r| r["id"] == id).unwrap();
                assert!(rule["fqdns"].as_array().unwrap().iter().any(|f| f == host), "{target}/{runtime}/{mode}: {host}");
                assert!(rule["ip_or_cidr"].as_str().unwrap().contains("10.9.0.4"));
            }
        }
    }
}

#[test]
fn whitelist_inbound_rules_follow_the_ingress() {
    for (target, runtime, rule_id) in [
        ("console", "container-apps", "console-inbound-https"),
        ("console", "aks", "aks-console-inbound"),
        ("lifecycle-hub", "container-apps", "hub-inbound-https"),
    ] {
        let internal = |egress: &EgressProfile| {
            let m = manifest(target, runtime, "private-backends", egress);
            let rules = m["rules"].as_array().unwrap().clone();
            let rule = rules.iter().find(|r| r["id"] == rule_id).unwrap();
            rule["service_tag"].as_str().unwrap_or("").starts_with("VirtualNetwork")
        };
        assert!(internal(&udr()) && internal(&nat()), "{rule_id}");
        assert!(!internal(&EgressProfile::default()), "{rule_id}");
    }
    // private-backends keeps the public AKS API server; only full-private closes it.
    let m = manifest("console", "aks", "private-backends", &udr());
    let api = m["rules"].as_array().unwrap().iter().find(|r| r["id"] == "aks-deploy-api-server").unwrap().clone();
    assert_eq!(api["service_tag"], "AzureCloud");
}

#[test]
fn peering_handoff_is_read_from_the_script_output_and_checked() {
    // Built by the script itself, so a change to the printed command fails here.
    let out = std::process::Command::new("bash")
        .args(["-c", "source \"$1\"; fdai_net_validate_options private-backends && fdai_net_peering_handoff \"$2\" peer-spoke true 'hub spoke'", "_"])
        .arg(repo_file(NETWORK_EGRESS_LIB_REL))
        .arg(SPOKE_ID)
        .env("FDAI_EGRESS_MODE", "udr")
        .env("FDAI_HUB_VNET_ID", HUB_ID)
        .env("FDAI_EGRESS_NEXT_HOP_IP", "10.9.0.4")
        .output()
        .unwrap();
    let log = String::from_utf8(out.stderr).unwrap();
    let diag = crate::hub_bootstrap_exec::classify_bootstrap_failure(&log);
    assert_eq!(diag.category, "azure_network_handoff_required");
    assert!(diag.is_handoff);
    assert!(diag.handoff_role.unwrap().contains("hub VNet"));
    let targets = parse_peering_handoffs(diag.handoff_commands.as_deref().unwrap());
    let [target, spoke] = targets.as_slice() else { panic!("expected both sides: {targets:?}") };
    assert_eq!(target.subscription_id, "22222222-2222-2222-2222-222222222222");
    assert_eq!((target.resource_group.as_str(), target.vnet_name.as_str()), ("rg-hub", "vnet-hub"));
    assert_eq!((target.peering_name.as_str(), target.remote_vnet_id.as_str()), ("peer-spoke", SPOKE_ID));
    assert!(SPOKE_ID.contains(&spoke.subscription_id) && SPOKE_ID.ends_with(&spoke.vnet_name));
    assert_eq!((spoke.peering_name.as_str(), spoke.remote_vnet_id.as_str()), ("peer-hub", HUB_ID));

    let peering = |state: &str, id: &str| json!({"peeringState": state, "remoteVirtualNetwork": {"id": id}});
    let ok = |p: Value| peering_verification(&[(target.clone(), Some(p))]).verified;
    assert!(ok(peering("Initiated", &SPOKE_ID.to_uppercase())));
    assert!(ok(peering("Connected", SPOKE_ID)));
    assert!(!ok(peering("Disconnected", SPOKE_ID)));
    assert!(!ok(peering("Connected", HUB_ID)));
    assert!(!peering_verification(&[(target.clone(), None)]).verified);
    // The administrator used another name than the command. The target VNet decides, not the name.
    let renamed = json!([
        {"name": "peer-spoke", "peeringState": "Connected", "remoteVirtualNetwork": {"id": HUB_ID}},
        {"name": "hub_to_fdai", "peeringState": "Connected", "remoteVirtualNetwork": {"id": SPOKE_ID.to_uppercase()}},
    ]);
    let found = peering_to(&renamed, &target.remote_vnet_id).unwrap();
    assert_eq!(found["name"], "hub_to_fdai");
    assert!(ok(found));
    assert!(peering_to(&json!([]), SPOKE_ID).is_none());
    // One side alone does not finish the handoff.
    let hub_side = (target.clone(), Some(peering("Initiated", SPOKE_ID)));
    let half = peering_verification(&[hub_side.clone(), (spoke.clone(), None)]);
    assert!(!half.verified && half.required_total == 2 && half.required_verified == 1);
    assert!(peering_verification(&[hub_side, (spoke.clone(), Some(peering("Connected", HUB_ID)))]).verified);
    assert!(parse_peering_handoffs("az network private-dns zone create -g rg -n x").is_empty());
    assert!(parse_peering_handoffs("az network vnet peering create -g rg -n x").is_empty());
}

#[tokio::test]
async fn check_runner_never_reports_a_pass_it_did_not_see() {
    let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-net-check").unwrap();
    let script = dir.join("check.sh");
    let line = |status: &str| format!("echo '{NETWORK_CHECK_PREFIX}{{\"id\":\"hub-vnet\",\"status\":\"{status}\",\"detail\":\"d\"}}'");
    let cases = [
        (format!("{}\nexit 0", line("pass")), vec!["pass"]),
        (format!("{}\nexit 1", line("fail")), vec!["fail"]),
        (format!("{}\nexit 1", line("pass")), vec!["pass", "unverified"]),
        (String::from("echo 'ERROR: bad option' >&2\nexit 2"), vec!["fail"]),
        (String::from("exit 0"), vec!["unverified"]),
        (String::from("exit 127"), vec!["unverified"]),
        (String::from("exec sleep 30"), vec!["unverified"]),
    ];
    for (body, expected) in cases {
        std::fs::write(&script, &body).unwrap();
        let checks = run_network_check(&script, &[], 1, |_| {}).await;
        assert_eq!(checks.iter().map(|c| c.status.as_str()).collect::<Vec<_>>(), expected, "{body}");
    }
    // Each line arrives while the script still runs, and a command is not a result.
    std::fs::write(&script, format!("echo '{NETWORK_COMMAND_PREFIX}az version'\n{}\nsleep 1", line("pass"))).unwrap();
    let (started, mut seen) = (std::time::Instant::now(), Vec::new());
    let checks = run_network_check(&script, &[], 20, |l| seen.push((l.to_string(), started.elapsed()))).await;
    assert_eq!((checks.len(), checks[0].status.as_str()), (1, "pass"));
    assert_eq!(seen[0].0, format!("{NETWORK_COMMAND_PREFIX}az version"));
    assert!(seen.len() == 2 && started.elapsed() - seen[1].1 > Duration::from_millis(500), "{seen:?}");

    // The real script accepts the arguments that the Hub builds. A public profile needs no Azure.
    let real = repo_file(NETWORK_CHECK_SCRIPT_REL);
    let rejected = run_network_check(&real, &[String::from("--network-mode"), String::from("private-backends"), String::from("--egress-mode"), String::from("bad")], 20, |_| {}).await;
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0].status, "fail");
    assert!(rejected[0].detail.contains("--egress-mode"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn facts_of_a_failed_test_are_bounded_and_readable() {
    let long = "x".repeat(5000);
    let output = format!(
        "noise\n{NETWORK_EVIDENCE_PREFIX}{}\n{NETWORK_EVIDENCE_PREFIX}{}\n{NETWORK_EVIDENCE_PREFIX}not json\n{NETWORK_CHECK_PREFIX}{}\n",
        json!({"kind": "channel", "host": "a.example", "stage": "tcp", "attempts": 21, "tls_ms": null, "error": long, "more": vec!["y"; 50]}),
        json!({"kind": "unknown", "host": "b.example"}),
        json!({"id": "channel:a.example", "status": "fail", "detail": "d"}),
    );
    let facts = parse_network_evidence(&output);
    assert_eq!(facts.len(), 1, "{facts:?}");
    assert_eq!(facts[0]["error"].as_str().unwrap().len(), 240);
    assert_eq!(facts[0]["more"].as_array().unwrap().len(), 8);
    assert_eq!(parse_network_evidence(&output.repeat(100)).len(), 32);
    // A fact is not a check, so it changes no count.
    assert_eq!(parse_network_checks(&output).len(), 1);

    let route = json!({"kind": "route", "table": "rt-spoke", "missing": false, "note": "", "routes": [{"prefix": "0.0.0.0/0", "next_hop": "10.9.0.4"}]});
    let line = evidence_line(&route);
    assert!(line.starts_with("Network detail route: ") && line.contains("table=rt-spoke") && !line.contains("note"), "{line}");
    assert!(line.contains("0.0.0.0/0") && line.contains("10.9.0.4"), "{line}");
}
