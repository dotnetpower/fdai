// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Invented records, written the way each maker documents them. No real log is used.
use fdai_http_runtime::serde_json::json;

use super::super::network_egress::subnets_for_tests;
use super::*;

const NOW: i64 = 1_780_272_000_000;

fn read(row: Value) -> FirewallRows {
    map_firewall_rows(&[row], &subnets_for_tests(&["10.1.0.0/24"]), NOW)
}

/// The query judges the same words with the same lists, so this covers both sides.
#[test]
fn every_maker_says_allowed_and_blocked_in_its_own_words() {
    for (maker, allowed, blocked) in [
        ("Palo Alto", &["allow", "alert", "continue"][..], &["deny", "drop", "drop icmp", "reset both", "reset-client", "sinkhole", "block-url", "random-drop"][..]),
        ("Fortinet", &["accept", "close", "timeout", "client-rst", "server-rst", "ip-conn", "start", "detected", "passthrough"], &["deny", "dropped", "blocked", "reset", "clear_session"]),
        ("Check Point", &["accept", "allow", "encrypt", "decrypt", "detect", "bypass"], &["drop", "reject", "block", "prevent"]),
        ("Cisco", &["built", "permitted", "would be blocked", "would be dropped", "partially dropped", "alerted", "monitor", "rewrite"], &["denied", "block", "blocked", "dropped", "rejected"]),
        ("SonicWall and Barracuda", &["forward", "allow"], &["drop", "deny", "block"]),
        ("Forcepoint", &["permit", "terminate (failed)", "wait for rpc reply"], &["discard", "refuse", "terminate", "terminate (reset)"]),
        ("Juniper and Sophos", &["permit", "allowed"], &["deny", "denied", "reject", "not allowed"]),
    ] {
        for word in allowed {
            assert_eq!(stopped(word), Some(false), "{maker} {word}");
        }
        for word in blocked {
            assert_eq!(stopped(word), Some(true), "{maker} {word}");
        }
    }
    for word in ["", "na", "mgmt", "7", "\u{d5c8}\u{c6a9}"] {
        assert_eq!(stopped(word), None, "{word}");
    }
}

#[test]
fn an_unknown_word_is_neither_allowed_traffic_nor_a_watched_network() {
    let row = |act: &str| json!({"Kind": "allowed", "Act": act, "Source": "10.1.0.9", "Destination": "203.0.113.9", "Bytes": 5});
    assert_eq!(read(row("accept")).flows.len(), 1);
    assert!(read(row("zugelassen")).flows.is_empty());
    let seen = |rows, blocked, unread| {
        let got = read(json!({"Kind": "seen", "Source": "10.1.0.8", "Rows": rows, "Blocked": blocked, "Unread": unread}));
        got.seen.into_iter().map(|(kind, _)| kind).collect::<Vec<_>>()
    };
    assert_eq!(seen(0, 0, 5), [SEEN_FIREWALL_UNREAD]);
    assert_eq!(seen(1, 2, 0), [SEEN_FIREWALL_ALLOWED, SEEN_FIREWALL_BLOCKED]);
}

#[test]
fn logs_that_cannot_be_judged_are_named_with_the_reason() {
    let reason = |vendor: &str, flows: u64, leaves: u64, readable: u64, unknown: u64| {
        let got = read(json!({"Kind": "source", "Vendor": vendor, "Product": "P", "Act": "zugelassen",
            "Flows": flows, "Leaves": leaves, "Readable": readable, "Unknown": unknown}));
        (got.unread.first().map(|u| u.reason.clone()).unwrap_or_default(), got.seen.len())
    };
    assert_eq!(reason("Any Maker", 9, 9, 0, 9), (String::from("unknown_action"), 0));
    assert_eq!(reason("Any Maker", 9, 9, 4, 5), (String::from("unknown_action"), 0));
    assert_eq!(reason("Any Maker", 9, 9, 8, 1), (String::new(), 2));
    assert_eq!(reason("Cisco", 9, 9, 2, 0), (String::new(), 2), "ends of sessions carry no action");
    assert_eq!(reason("Any Maker", 9, 0, 0, 0), (String::new(), 0), "nothing left the network");
    assert_eq!(reason("Fortinet", 0, 0, 0, 0), (String::from("no_traffic"), 0));
    assert_eq!(reason("Some Vault", 0, 0, 0, 0), (String::new(), 0), "not every sender is a firewall");
    let plain = read(json!({"Kind": "syslog", "Vendor": "Cisco", "Rows": 4}));
    assert_eq!((plain.unread[0].source.as_str(), plain.unread[0].reason.as_str()), ("Cisco", "syslog"));
}

fn threat(vendor: &str, class: &str, activity: &str, severity: &str, act: &str, inside: bool) -> Value {
    json!({"Kind": "threat", "Vendor": vendor, "Product": if vendor.starts_with("Palo") { "PAN-OS" } else { "P" }, "Class": class,
        "Activity": activity, "Severity": severity, "Act": act, "Inside": inside, "Source": "10.1.0.9", "Destination": "203.0.113.9", "Rows": 3})
}

#[test]
fn threats_of_different_makers_are_read_the_same_way() {
    for (row, blocked) in [
        (threat("Palo Alto Networks", "spyware", "THREAT", "4", "reset-both", true), true),
        (threat("Palo Alto Networks", "vulnerability", "THREAT", "3", "alert", true), false),
        (threat("Palo Alto Networks", "THREAT", "spyware", "Critical", "sinkhole", true), true),
        (threat("Fortinet", "16384", "utm:ips signature", "high", "dropped", true), true),
        (threat("Fortinet", "18432", "utm:anomaly", "critical", "detected", true), false),
        (threat("Check Point", "Anti-Bot", "Anti-Bot", "Very-High", "detect", true), false),
        (threat("Cisco", "INTRUSION:400", "x", "8", "would be blocked", true), false),
        (threat("SonicWall", "x", "ips", "9", "drop", true), true),
        (threat("Barracuda", "x", "ips", "1", "block", true), true),
        (threat("New Maker", "x", "malware", "", "zugelassen", true), false),
    ] {
        let got = read(row.clone()).threats;
        assert_eq!((got.len(), got[0].blocked, got[0].subscription_id.as_str()), (1, blocked, "sub-1"), "{row}");
    }
    for row in [
        threat("Palo Alto Networks", "url", "THREAT", "4", "block-url", true),
        threat("Palo Alto Networks", "THREAT", "url", "4", "block-url", true),
        threat("Palo Alto Networks", "spyware", "THREAT", "2", "alert", true),
        threat("Palo Alto Networks", "spyware", "THREAT", "3", "drop", true),
        threat("Palo Alto Networks", "scan", "THREAT", "3", "alert", false),
        threat("Fortinet", "x", "utm:ips", "info", "detected", true),
        threat("SonicWall", "x", "ips", "6", "forward", true),
        threat("Barracuda", "x", "ips", "6", "allow", true),
    ] {
        assert!(read(row.clone()).threats.is_empty(), "{row}");
    }
}

#[test]
fn an_address_used_by_two_networks_is_not_assigned_to_either() {
    let seen = json!({"Kind": "seen", "Source": "10.1.0.8", "Rows": 5, "Blocked": 0});
    let twice = subnets_for_tests(&["10.1.0.0/24", "10.1.0.0/24"]);
    assert!(map_firewall_rows(&[seen.clone()], &twice, NOW).seen.is_empty());
    assert_eq!(map_firewall_rows(&[seen], &twice[..1], NOW).seen, [(SEEN_FIREWALL_ALLOWED, twice[0].id.clone())]);
}

#[test]
fn both_tables_share_one_judgement_and_the_word_lists_are_plain() {
    let tail = |q: &'static str| q.split("| extend Cisco =").nth(1).map(str::to_string);
    assert!(tail(LA_FIREWALL_15M_KQL).is_some());
    assert_eq!(tail(LA_FIREWALL_15M_KQL), tail(LA_CLOUD_NGFW_15M_KQL));
    // The query uses the lists as a regular expression, Rust as words.
    for list in [stopped!(), let_through!(), not_stopped!()] {
        assert!(list.chars().all(|c| c.is_ascii_lowercase() || "|- ".contains(c)), "{list}");
    }
}
