// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One situation that must be reported and one ordinary situation that must stay quiet, for every
//! mandatory control. A new control without both fails here.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use super::super::entra_signin_detector::EntraSignInRecord;
use super::periodic_and_extended_rules::InfraDriftKind;
use super::*;
use MandatoryEvaluationStatus::{Compliant, Violated};

/// 2026-06-02 01:30 KST, a Tuesday night.
const NIGHT: i64 = 1_780_331_400_000;
/// 2026-06-02 14:30 KST.
const DAY: i64 = NIGHT + 13 * 3_600_000;
const SUB: &str = "00000000-0000-0000-0000-000000000001";
const CI: &str = "pipeline-app-id";
const OUTSIDER: &str = "someone@example.invalid";
const VAULT: &str = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.KeyVault/vaults/kv";
const AI: &str = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/ai";

fn policy() -> MandatoryMonitoringPolicy {
    let set = |v: &str| BTreeSet::from([v.to_string()]);
    let mut p = MandatoryMonitoringPolicy {
        cicd_principals: vec![String::from(CI)],
        approved_ai_subscriptions: vec![String::from(SUB)],
        approved_ai_regions: vec![String::from("koreacentral")],
        enable_kudu_artifact_probe: true,
        approved_slot_names: vec![String::from("staging")],
        allowed_egress_destinations: vec![String::from("example.org")],
        allowed_disk_export_callers: vec![String::from(CI)],
        required_defender_plans: vec![String::from("KeyVaults")],
        known_ips_by_actor: BTreeMap::from([(String::from(CI), set("198.51.100.1"))]),
        known_kv_callers: BTreeMap::from([(String::from(VAULT), set(CI))]),
        known_aoai_ips: BTreeMap::from([(String::from(AI), set("198.51.100.1"))]),
        ..MandatoryMonitoringPolicy::default()
    };
    p.approved_aoai_model_max_capacity.insert(String::from("gpt-4o-mini"), 50);
    p
}

type Input = MandatoryMonitoringInput;

fn event(operation: &str, caller: &str, edit: impl FnOnce(&mut MandatoryArmEvent)) -> Input {
    let mut ev = MandatoryArmEvent {
        timestamp_ms: DAY,
        subscription_id: String::from(SUB),
        caller: caller.to_string(),
        caller_ip: String::from("198.51.100.1"),
        operation: operation.to_string(),
        resource_id: format!("/subscriptions/{SUB}/resourceGroups/rg/providers/P/t/name"),
        status: String::from("Succeeded"),
        ..MandatoryArmEvent::default()
    };
    edit(&mut ev);
    Input { arm_events: vec![ev], ..Input::default() }
}

fn scalar(key: &'static str, value: &'static str) -> impl FnOnce(&mut MandatoryArmEvent) {
    move |ev| {
        ev.request_scalars.insert(key.to_string(), value.to_string());
    }
}

/// The setting that Azure Policy adds to a new resource.
fn by_policy(ev: &mut MandatoryArmEvent) {
    ev.resource_id.push_str("/providers/Microsoft.Insights/diagnosticSettings/setByPolicy-Example");
    ev.is_enabled_after = Some(true);
}

fn deletions(count: i64) -> Input {
    let one = event("Microsoft.Compute/virtualMachines/delete", OUTSIDER, |_| {}).arm_events.remove(0);
    let arm_events = (0..count)
        .map(|i| MandatoryArmEvent {
            timestamp_ms: DAY + i * 1_000,
            resource_id: format!("/subscriptions/{SUB}/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm{i}"),
            ..one.clone()
        })
        .collect();
    Input { arm_events, ..Input::default() }
}

fn traffic(edit: impl FnOnce(&mut AppServiceTrafficSample)) -> Input {
    let mut s = AppServiceTrafficSample {
        resource_id: String::from("/subscriptions/s/app"),
        timestamp_ms: NIGHT,
        baseline_sample_days: 14,
        requests_count: 10,
        bytes_sent: 50_000_000,
        bytes_sent_14d_avg: 40_000_000,
        ..AppServiceTrafficSample::default()
    };
    edit(&mut s);
    Input { app_traffic_samples: vec![s], ..Input::default() }
}

fn drift(kind: InfraDriftKind) -> Input {
    let delta = InfraDriftDelta {
        resource_id: String::from("/subscriptions/s/slot"),
        subscription_id: String::from(SUB),
        timestamp_ms: DAY,
        caller: String::from(CI),
        caller_ip: String::new(),
        kind,
    };
    Input { infra_drift_deltas: vec![delta], ..Input::default() }
}

fn app_config(package: &str, basic_auth: bool) -> Input {
    let sample = AppServiceConfigDriftSample {
        resource_id: String::from("/subscriptions/s/app"),
        website_run_from_package: package.to_string(),
        scm_basic_auth_enabled: basic_auth,
        ..AppServiceConfigDriftSample::default()
    };
    Input { weekly_app_config_samples: vec![sample], ..Input::default() }
}

fn sign_in(factor: &str) -> Input {
    let record = EntraSignInRecord {
        timestamp_ms: DAY,
        user_principal_name: String::from(OUTSIDER),
        error_code: Some(0),
        authentication_requirement: factor.to_string(),
        app_display_name: String::from("Azure Portal"),
        ..EntraSignInRecord::default()
    };
    Input { entra_signins: vec![record], ..Input::default() }
}

fn risk(state: &str) -> Input {
    let sample = EntraRiskEventSample {
        timestamp_ms: DAY,
        user_principal_name: String::from(OUTSIDER),
        risk_event_type: String::from("leakedCredentials"),
        risk_level: String::from("high"),
        risk_state: state.to_string(),
        ..EntraRiskEventSample::default()
    };
    Input { entra_risk_events: vec![sample], ..Input::default() }
}

fn egress(destination: &str) -> Input {
    let flow = EgressFlowSample {
        timestamp_ms: DAY,
        source_resource_id: String::from("/subscriptions/s/vm"),
        destination: destination.to_string(),
        bytes_sent: 10,
        telemetry_source: String::from("azure_firewall"),
        ..EgressFlowSample::default()
    };
    Input { egress_flow_samples: vec![flow], ..Input::default() }
}

fn cost(value: u64) -> Input {
    let spike = CostUsageSpikeSample { timestamp_ms: DAY, current_value: value, threshold_value: 100, ..Default::default() };
    Input { cost_usage_spikes: vec![spike], ..Input::default() }
}

fn app_audit(operation: &str) -> Input {
    let ev = EntraSpAuditEvent { timestamp_ms: DAY, actor: String::from(OUTSIDER), operation: operation.to_string(), ..Default::default() };
    Input { sp_audit_events: vec![ev], ..Input::default() }
}

fn app_sign_in(ip: &str) -> Input {
    let sample = SpSignInSample {
        timestamp_ms: DAY,
        sp_id: String::from(CI),
        source_ip: ip.to_string(),
        baseline_sample_days: 14,
        ..SpSignInSample::default()
    };
    Input { sp_signin_samples: vec![sample], ..Input::default() }
}

fn vault_read(caller: &str) -> Input {
    let sample = KeyVaultAccessSample {
        timestamp_ms: DAY,
        vault_id: String::from(VAULT),
        caller: caller.to_string(),
        secret_read_count: 1,
        operation_name: String::from("SecretGet"),
        baseline_sample_days: Some(14),
        ..KeyVaultAccessSample::default()
    };
    Input { kv_access_samples: vec![sample], ..Input::default() }
}

fn ai_use(ip: &str) -> Input {
    let sample = AoaiUsageWindowSample {
        timestamp_ms: DAY,
        resource_id: String::from(AI),
        caller_ip: ip.to_string(),
        total_requests: 5,
        baseline_requests_avg: 5,
        baseline_sample_days: 14,
        ..AoaiUsageWindowSample::default()
    };
    Input { aoai_usage_samples: vec![sample], ..Input::default() }
}

fn defender(plan: &str) -> Input {
    let posture = DefenderPlanPosture { subscription_id: String::from(SUB), enabled_standard_plans: vec![plan.to_string()] };
    Input { defender_postures: vec![posture], ..Input::default() }
}

fn directory(operation: &str, role: &str, target: &str) -> Input {
    let ev = EntraDirectoryAuditEvent {
        timestamp_ms: DAY,
        operation: operation.to_string(),
        result: String::from("success"),
        actor: String::from("admin@example.invalid"),
        target_id: String::from("00000000-0000-0000-0000-0000000000aa"),
        target_name: target.to_string(),
        role_name: role.to_string(),
        ..EntraDirectoryAuditEvent::default()
    };
    Input { entra_directory_events: vec![ev], ..Input::default() }
}

/// `(control, must be reported, must stay quiet)`.
fn matrix() -> Vec<(&'static str, Input, Input)> {
    let nop = |_: &mut MandatoryArmEvent| {};
    let pna = |v: &'static str| move |ev: &mut MandatoryArmEvent| ev.public_network_access = v.to_string();
    let region = |v: &'static str| move |ev: &mut MandatoryArmEvent| {
        ev.location = v.to_string();
        ev.is_new_resource = true;
    };
    let role = |v: &'static str| move |ev: &mut MandatoryArmEvent| ev.role_definition = v.to_string();
    let deploy = |model: &'static str| move |ev: &mut MandatoryArmEvent| {
        ev.deployment_model = model.to_string();
        ev.deployment_capacity = Some(10);
        ev.deployment_sku = String::from("Standard");
    };
    let refused = |ev: &mut MandatoryArmEvent| ev.status = String::from("Failed");
    let reader = "acdd72a7-3385-48ef-bd42-f606fba81ae7";
    let ai_write = "Microsoft.CognitiveServices/accounts/write";
    let deployment = "Microsoft.CognitiveServices/accounts/deployments/write";
    let vm_write = "Microsoft.Compute/virtualMachines/write";
    let slot = |name: &str| InfraDriftKind::SlotCreated { slot_name: name.to_string() };
    vec![
        ("al-01", event("Microsoft.Web/sites/publishxml/action", OUTSIDER, nop), event("Microsoft.Web/sites/publishxml/action", CI, nop)),
        (
            "al-02",
            event("Microsoft.Web/sites/listPublishingCredentials", "", nop),
            event("Microsoft.Web/sites/listPublishingCredentials/action", CI, nop),
        ),
        ("al-03", event("Microsoft.Web/sites/config/list/action", OUTSIDER, nop), event("Microsoft.Web/sites/config/list/action", CI, nop)),
        ("al-04", event("Microsoft.Web/sites/host/listkeys/action", OUTSIDER, nop), event("Microsoft.Web/sites/host/listkeys/action", CI, nop)),
        (
            "al-05",
            event("Microsoft.Web/sites/start/action", OUTSIDER, |ev| {
                ev.site_state_before = String::from("Stopped");
                ev.timestamp_ms = NIGHT;
            }),
            event("Microsoft.Web/sites/start/action", CI, nop),
        ),
        (
            "al-06",
            event("Microsoft.Authorization/roleAssignments/write", OUTSIDER, role(OWNER_ROLE_DEF_GUID)),
            event("Microsoft.Authorization/roleAssignments/write", OUTSIDER, role(reader)),
        ),
        (
            "al-07",
            event("Microsoft.Compute/virtualMachines/runCommand/action", CI, nop),
            event("Microsoft.Compute/virtualMachines/runCommand/action", OUTSIDER, refused),
        ),
        ("al-08", event(ai_write, OUTSIDER, region("westeurope")), event(ai_write, OUTSIDER, region("koreacentral"))),
        (
            "al-09",
            event("Microsoft.Web/sites/write", OUTSIDER, |ev| ev.is_new_resource = true),
            event("Microsoft.Web/sites/write", OUTSIDER, nop),
        ),
        (
            "al-10",
            event("Microsoft.KeyVault/vaults/write", OUTSIDER, pna("Enabled")),
            event("Microsoft.KeyVault/vaults/write", OUTSIDER, pna("Disabled")),
        ),
        (
            "al-11",
            event("Microsoft.Compute/virtualMachines/runCommands/write", OUTSIDER, nop),
            event("Microsoft.Compute/virtualMachines/runCommands/write", OUTSIDER, refused),
        ),
        (
            "al-12",
            event("Microsoft.Authorization/elevateAccess/action", OUTSIDER, nop),
            event("Microsoft.Authorization/elevateAccess/action", OUTSIDER, refused),
        ),
        (
            "al-13",
            event("Microsoft.Authorization/roleDefinitions/write", OUTSIDER, nop),
            event("Microsoft.Authorization/roleDefinitions/read", OUTSIDER, nop),
        ),
        (
            "al-14",
            event("Microsoft.Insights/diagnosticSettings/delete", CI, nop),
            event("Microsoft.Insights/diagnosticSettings/write", CI, |ev| ev.is_enabled_after = Some(true)),
        ),
        (
            "al-14",
            event("Microsoft.Insights/diagnosticSettings/write", OUTSIDER, by_policy),
            event("Microsoft.Insights/diagnosticSettings/write", "00000000-0000-0000-0000-000000000003", by_policy),
        ),
        (
            "al-15",
            event("Microsoft.Authorization/policyAssignments/delete", CI, nop),
            event("Microsoft.Authorization/policyAssignments/write", CI, scalar(REQ_ENFORCEMENT_MODE, "Default")),
        ),
        (
            "al-16",
            event("Microsoft.Authorization/locks/delete", CI, nop),
            event("Microsoft.Authorization/locks/write", OUTSIDER, nop),
        ),
        (
            "al-17",
            event("Microsoft.Security/pricings/write", CI, |ev| ev.pricing_tier = String::from("Free")),
            event("Microsoft.Security/pricings/write", OUTSIDER, |ev| ev.pricing_tier = String::from("Standard")),
        ),
        (
            "al-18",
            event("Microsoft.Web/sites/basicPublishingCredentialsPolicies/write", CI, |ev| ev.allow_basic_auth = Some(true)),
            event("Microsoft.Web/sites/basicPublishingCredentialsPolicies/write", OUTSIDER, |ev| ev.allow_basic_auth = Some(false)),
        ),
        (
            "al-19",
            event("Microsoft.CognitiveServices/accounts/listKeys/action", OUTSIDER, nop),
            event("Microsoft.CognitiveServices/accounts/listKeys/action", CI, nop),
        ),
        ("al-20", event(deployment, CI, deploy("unlisted-model")), event(deployment, OUTSIDER, deploy("gpt-4o-mini"))),
        (
            "al-21",
            event("Microsoft.Storage/storageAccounts/listKeys/action", OUTSIDER, nop),
            event("Microsoft.Storage/storageAccounts/listKeys/action", CI, nop),
        ),
        (
            "al-22",
            event("Microsoft.Compute/disks/beginGetAccess/action", OUTSIDER, nop),
            event("Microsoft.Compute/disks/beginGetAccess/action", CI, nop),
        ),
        (
            "al-23",
            event("Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action", OUTSIDER, nop),
            event("Microsoft.ContainerService/managedClusters/listClusterUserCredential/action", OUTSIDER, nop),
        ),
        (
            "al-24",
            event("Microsoft.RecoveryServices/vaults/backupconfig/write", OUTSIDER, scalar(REQ_SOFT_DELETE_STATE, "Disabled")),
            event("Microsoft.RecoveryServices/vaults/backupconfig/write", OUTSIDER, scalar(REQ_SOFT_DELETE_STATE, "Enabled")),
        ),
        (
            "al-25",
            event("Microsoft.KeyVault/vaults/delete", OUTSIDER, nop),
            event("Microsoft.KeyVault/vaults/write", OUTSIDER, pna("Disabled")),
        ),
        (
            "al-26",
            event("Microsoft.ManagedIdentity/userAssignedIdentities/federatedIdentityCredentials/write", OUTSIDER, nop),
            event("Microsoft.ManagedIdentity/userAssignedIdentities/write", OUTSIDER, nop),
        ),
        (
            "al-27",
            event("Microsoft.ManagedServices/registrationAssignments/write", OUTSIDER, nop),
            event("Microsoft.ManagedServices/registrationAssignments/read", OUTSIDER, nop),
        ),
        (
            "al-28",
            event("Microsoft.Automation/automationAccounts/runbooks/publish/action", OUTSIDER, nop),
            event("Microsoft.Automation/automationAccounts/jobs/write", OUTSIDER, nop),
        ),
        (
            "al-29",
            event("Microsoft.DocumentDB/databaseAccounts/listKeys/action", OUTSIDER, nop),
            event("Microsoft.DocumentDB/databaseAccounts/listKeys/action", OUTSIDER, refused),
        ),
        (
            "al-30",
            event("Microsoft.Network/firewallPolicies/write", OUTSIDER, scalar(REQ_THREAT_INTEL_MODE, "Off")),
            event("Microsoft.Network/firewallPolicies/write", OUTSIDER, scalar(REQ_THREAT_INTEL_MODE, "Deny")),
        ),
        (
            "al-31",
            event(vm_write, OUTSIDER, scalar(REQ_VM_SIZE, "Standard_ND96asr_v4")),
            event(vm_write, OUTSIDER, scalar(REQ_VM_SIZE, "Standard_B2s")),
        ),
        (
            "al-32",
            event("Microsoft.OperationalInsights/workspaces/write", OUTSIDER, scalar(REQ_RETENTION_IN_DAYS, "4")),
            event("Microsoft.OperationalInsights/workspaces/write", OUTSIDER, scalar(REQ_RETENTION_IN_DAYS, "365")),
        ),
        ("pq-01", traffic(|s| s.is_stopped = true), traffic(|_| {})),
        ("pq-02", drift(slot("restore-1")), drift(slot("staging"))),
        ("pq-03", app_config("0", false), app_config("1", false)),
        ("ex-01", risk("atRisk"), risk("dismissed")),
        ("ex-02", sign_in("singleFactorAuthentication"), sign_in("multiFactorAuthentication")),
        (
            "ex-03",
            event("Microsoft.Storage/storageAccounts/listKeys/action", OUTSIDER, nop),
            event("Microsoft.Storage/storageAccounts/listKeys/action", CI, nop),
        ),
        ("ex-04", egress("198.51.100.77"), egress("api.example.org:443")),
        (
            "ex-05",
            event("Microsoft.Authorization/elevateAccess/action", OUTSIDER, nop),
            event("Microsoft.Authorization/locks/delete", OUTSIDER, nop),
        ),
        ("ex-06", cost(100), cost(99)),
        ("ex-07", app_audit("Add service principal credentials"), app_audit("Update service principal")),
        ("ex-08", app_sign_in("203.0.113.7"), app_sign_in("198.51.100.1")),
        ("ex-09", vault_read(OUTSIDER), vault_read(CI)),
        ("ex-10", ai_use("203.0.113.7"), ai_use("198.51.100.1")),
        ("ex-11", defender("StorageAccounts"), defender("KeyVaults")),
        ("ex-12", deletions(20), deletions(19)),
        (
            "ex-13",
            directory("Add member to role", "Global Administrator", OUTSIDER),
            directory("Add member to role", "Directory Readers", OUTSIDER),
        ),
        (
            "ex-14",
            directory("Admin registered security info", "", OUTSIDER),
            directory("User deleted security info", "", OUTSIDER),
        ),
        ("ex-15", directory("Set domain authentication", "", "example.invalid"), directory("Verify domain", "", "example.invalid")),
    ]
}

#[test]
fn every_control_reports_its_case_and_stays_quiet_otherwise() {
    let matrix = matrix();
    let covered: BTreeSet<String> = matrix.iter().map(|(id, ..)| format!("fdai.mon.{id}")).collect();
    let all: BTreeSet<String> = mandatory_control_ids().into_iter().map(String::from).collect();
    assert_eq!(covered, all);
    let mut wrong = Vec::new();
    for (id, bad, good) in matrix {
        for (mut input, expected) in [(bad, Violated), (good, Compliant)] {
            input.now_ms = DAY + 60_000;
            let report = evaluate_mandatory_monitoring(&input, &policy());
            let got = report.control_statuses[&format!("fdai.mon.{id}")];
            if got != expected {
                wrong.push(format!("{id}: expected {expected:?}, got {got:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_control_without_its_evidence_is_never_called_normal() {
    let report = evaluate_mandatory_monitoring(&Input { now_ms: DAY, ..Input::default() }, &policy());
    for (id, status) in &report.control_statuses {
        assert_eq!(*status, MandatoryEvaluationStatus::Unobserved, "{id}");
    }
}
