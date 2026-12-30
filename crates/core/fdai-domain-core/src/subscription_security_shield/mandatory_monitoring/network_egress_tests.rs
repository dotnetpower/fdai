// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invented firewalls and networks.
#![forbid(unsafe_code)]

use super::*;

fn threat(from_inside: bool, blocked: bool) -> FirewallThreatSample {
    FirewallThreatSample { from_inside, blocked, source: String::from("10.0.0.9"), destination: String::from("203.0.113.9"), count: 1, ..Default::default() }
}

fn judge(evidence: &EgressEvidence, events: &[MandatoryArmEvent]) -> Vec<MandatoryControlFinding> {
    let mut out = Vec::new();
    evaluate_network_egress(evidence, events, 100, &mut out);
    out
}

#[test]
fn what_the_firewall_stopped_from_the_internet_is_no_alert() {
    let priority = |inside, blocked| {
        judge(&EgressEvidence { threats: vec![threat(inside, blocked)], ..Default::default() }, &[]).first().map(|f| f.priority)
    };
    assert_eq!(priority(false, true), None);
    assert_eq!(priority(true, true), Some(MandatoryPriority::Medium));
    assert_eq!(priority(true, false), Some(MandatoryPriority::High));
    assert_eq!(priority(false, false), Some(MandatoryPriority::High));
}

#[test]
fn only_the_machines_on_the_way_out_count_when_deleted() {
    let evidence = EgressEvidence { appliances: [String::from("/vm/fw")].into(), ..Default::default() };
    let deleted = |id: &str, status: &str| {
        judge(&evidence, &[MandatoryArmEvent {
            operation: String::from("Microsoft.Compute/virtualMachines/delete"),
            resource_id: String::from(id),
            status: String::from(status),
            ..Default::default()
        }])
        .len()
    };
    assert_eq!((deleted("/VM/fw", "Succeeded"), deleted("/vm/web", "Succeeded"), deleted("/vm/fw", "Failed")), (1, 0, 0));
}

#[test]
fn the_notice_names_only_networks_without_records() {
    let path = |name: &str, watch| EgressPath { network_id: format!("/n/{name}"), watch, ..Default::default() };
    assert!(egress_path_advisory(&[path("a", EgressWatch::Watched)], &[]).is_none());
    let advisory = egress_path_advisory(&[path("a", EgressWatch::Watched), path("b", EgressWatch::BlockedOnly)], &[]).expect("notice");
    assert!(advisory.summary_ko.contains("2개 중 1개") && advisory.summary_ko.contains(": b.") && advisory.summary_ko.contains("막은 통신만"));
    assert!(advisory.summary_en.contains("1 of 2"));
    let unread = [UnreadLog { source: String::from("New Maker Wall"), reason: String::from("syslog"), ..UnreadLog::default() }];
    let advisory = egress_path_advisory(&[path("a", EgressWatch::Watched)], &unread).expect("notice");
    assert!(advisory.summary_ko.contains("New Maker Wall") && !advisory.summary_ko.contains("네트워크 경로"));
    assert!(!WayOut::Learned.is_guarded());
}
