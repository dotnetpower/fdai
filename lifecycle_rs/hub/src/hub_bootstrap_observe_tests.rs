// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn default_scope_is_the_root_management_group() {
    let profile = ObserveProfile::parse(None, Some(" "), &[], &[]).unwrap();
    assert_eq!(profile, ObserveProfile::default());
    assert_eq!(profile.cli_args().unwrap(), ["--observe-scope", "management-group"]);
    assert!(profile.plan_summary().starts_with("Read access: root management group"));
}

#[test]
fn each_scope_passes_only_its_own_options() {
    let cases = [
        (("management-group", Some("mg-platform"), &[][..]), " --observe-scope management-group --observe-management-group mg-platform"),
        (("subscription", None, &[][..]), " --observe-scope subscription"),
        (("rg", None, &[][..]), " --observe-scope rg"),
        (("rg", None, &["rg-a", " rg-b ", "RG-A", ""][..]), " --observe-scope rg --observe-rgs rg-a,rg-b"),
        (("rg", None, &["rg-(x)"][..]), " --observe-scope rg --observe-rgs \"rg-(x)\""),
    ];
    for ((scope, group, groups), expected) in cases {
        let profile = ObserveProfile::parse(Some(scope), group, &names(groups), &[]).unwrap();
        assert_eq!(profile.cli_suffix(), expected);
    }
}

#[test]
fn invalid_and_unused_values_are_refused() {
    let long = "a".repeat(91);
    let cases = [
        ("tenant", None, vec![], "invalid_observe_scope"),
        ("management-group", Some("mg; az logout"), vec![], "invalid_observe_management_group"),
        ("management-group", Some("$(id)"), vec![], "invalid_observe_management_group"),
        ("management-group", Some("--yes"), vec![], "invalid_observe_management_group"),
        ("management-group", Some(long.as_str()), vec![], "invalid_observe_management_group"),
        ("subscription", Some("mg-platform"), vec![], "observe_management_group_requires_scope"),
        ("rg", None, names(&["rg-a", "rg b`id`"]), "invalid_observe_resource_groups"),
        ("subscription", None, names(&["rg-a"]), "observe_resource_groups_require_scope"),
        ("rg", None, (0..51).map(|i| format!("rg-{i}")).collect(), "too_many_observe_resource_groups"),
    ];
    for (scope, group, groups, code) in cases {
        assert_eq!(ObserveProfile::parse(Some(scope), group, &groups, &[]), Err(code));
    }
    // A stored value is checked again before it reaches the command line.
    let tampered = ObserveProfile { observe_scope: String::from("rg --yes"), ..ObserveProfile::default() };
    assert_eq!(tampered.cli_args(), Err("invalid_observe_scope"));
}

#[test]
fn payload_and_review_target_round_trip() {
    let read = |v: Value| ObserveProfile::from_payload(v.as_object().unwrap());
    assert_eq!(read(json!({"region": "koreacentral"})), Ok(None));
    let list = read(json!({"observe_scope": "rg", "observe_resource_groups": "rg-a, rg-b"})).unwrap().unwrap();
    assert_eq!(list.observe_resource_groups, ["rg-a", "rg-b"]);
    assert_eq!(read(json!({"observe_scope": 1})), Err("invalid_observe_scope"));
    assert_eq!(read(json!({"observe_scope": "rg", "observe_resource_groups": [1]})), Err("invalid_observe_resource_groups"));

    let mut target = json!({});
    list.insert_into(&mut target);
    let fallback = ObserveProfile::default();
    assert_eq!(ObserveProfile::from_review_target(Some(&target), &fallback), list);
    assert_eq!(ObserveProfile::from_review_target(Some(&json!({})), &list), list);
    // A checkpoint saved before the field existed keeps the installer default.
    assert_eq!(serde_json::from_value::<ObserveProfile>(json!({})).unwrap(), fallback);
}

#[test]
fn support_log_masks_every_name_of_the_read_scope() {
    let profile = ObserveProfile {
        observe_management_group: Some(String::from("mg-platform")),
        observe_resource_groups: vec![String::from("rg-one"), String::from("rg-two")],
        ..ObserveProfile::default()
    };
    let names: Vec<_> = profile.identifiers().collect();
    assert_eq!(names, [("res", "mg-platform"), ("rg", "rg-one"), ("rg", "rg-two")]);
}

const A: &str = "00000000-0000-0000-0000-00000000000a";
const B: &str = "00000000-0000-0000-0000-00000000000b";

#[test]
fn a_selection_has_one_stable_form() {
    let raw = [format!("{B}/rg-(b)"), format!("{B}/RG-A"), A.to_uppercase(), format!("{A}/rg-x"), format!(" {B}/rg-a "), String::new()];
    let profile = ObserveProfile::parse(Some("selected"), None, &[], &raw).unwrap();
    assert_eq!(profile.observe_targets, [A.to_string(), format!("{B}/rg-(b)"), format!("{B}/RG-A")]);
    assert_eq!(profile.cli_suffix(), format!(" --observe-scope selected --observe-targets \"{A},{B}/rg-(b),{B}/RG-A\""));
    assert!(profile.plan_summary().starts_with("Read access: 1 selected subscription(s), 2 selected resource group(s) ("));
    let masked: Vec<_> = profile.identifiers().collect();
    assert_eq!(masked, [("sub", A), ("sub", B), ("rg", "rg-(b)"), ("sub", B), ("rg", "RG-A")]);
    let mut target = json!({});
    profile.insert_into(&mut target);
    assert_eq!(ObserveProfile::from_review_target(Some(&target), &ObserveProfile::default()), profile);
}

#[test]
fn a_selection_that_is_empty_wrong_or_unused_is_refused() {
    let parse = |scope: &str, targets: &[String]| ObserveProfile::parse(Some(scope), None, &[], targets);
    assert_eq!(parse("selected", &[]), Err("observe_targets_required"));
    assert_eq!(parse("subscription", &names(&[A])), Err("observe_targets_require_scope"));
    for bad in ["rg-a", "$(id)", &format!("{A}/"), &format!("{A}/rg a"), &format!("{A}/rg/x"), &format!("{A}/$(id)"), &A.replace('-', "")] {
        assert_eq!(parse("selected", &names(&[bad])), Err("invalid_observe_targets"), "{bad}");
    }
    let many: Vec<String> = (0..=MAX_OBSERVE_TARGETS).map(|i| format!("{A}/rg-{i}")).collect();
    assert_eq!(parse("selected", &many), Err("too_many_observe_targets"));
    assert_eq!(parse("selected", &many[1..]).map(|p| p.observe_targets.len()), Ok(MAX_OBSERVE_TARGETS));
}

#[test]
fn the_reader_group_is_optional_and_needs_a_management_group() {
    let read = |v: Value| ObserveProfile::from_payload(v.as_object().unwrap());
    let of = |value: &str| read(json!({"observe_reader_group": value})).unwrap().unwrap().cli_suffix();
    assert_eq!(of(""), " --observe-scope management-group");
    assert_eq!(of("create"), " --observe-scope management-group --reader-group create");
    assert_eq!(of(A), format!(" --observe-scope management-group --reader-group {A}"));
    assert_eq!(read(json!({"observe_reader_group": "readers; id"})), Err("invalid_observe_reader_group"));
    assert_eq!(
        read(json!({"observe_scope": "subscription", "observe_reader_group": "create"})),
        Err("observe_reader_group_requires_scope")
    );
    let mut target = json!({});
    let chosen = read(json!({"observe_reader_group": A})).unwrap().unwrap();
    chosen.insert_into(&mut target);
    assert_eq!(ObserveProfile::from_review_target(Some(&target), &ObserveProfile::default()), chosen);
}
