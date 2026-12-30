// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use serde_json::{json, Value};

#[test]
fn the_approval_screen_knows_whether_the_person_may_decide() {
    let person = |status: u16, roles: Value| crate::upstream::UpstreamOutcome {
        reachable: true,
        status,
        payload: Some(json!({ "principal": { "roles": roles } })),
    };
    let decide = |status, roles| super::decider(&person(status, roles), false)["can_decide"].clone();
    assert_eq!(decide(200, json!(["owner"])), json!(true));
    assert_eq!(decide(200, json!(["Reader", "Approver"])), json!(true));
    assert_eq!(decide(200, json!(["Contributor"])), json!(false));
    // An answer without roles is not a refusal.
    assert_eq!(decide(200, json!([])), Value::Null);
    assert_eq!(decide(401, json!(["Contributor"])), Value::Null);
}
