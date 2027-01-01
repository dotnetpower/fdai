// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::{query, with_temp_database};
use super::super::tests::TestResult;
use super::*;

const CORE: &str = "11111111-1111-4111-8111-111111111111";
const MONITORING: &str = "43d0d8ad-25c7-4714-9337-8ba259a9fe05";
const NOW: i64 = 1_800_000_000_000;

fn own() -> BTreeMap<String, String> {
    [(CORE.to_string(), String::from("Core"))].into()
}

fn place(row: &str) -> Value {
    let kind = if row.contains("/providers/") { "microsoft.keyvault/vaults" } else if row.contains("resourceGroups") { "microsoft.resources/subscriptions/resourcegroups" } else { "microsoft.resources/subscriptions" };
    json!({ "id": row, "type": kind, "name": format!("name of {}", row.rsplit('/').next().unwrap_or("")) })
}

fn role(at: &str, scope: &str, role: &str, principal: &str) -> Value {
    json!({
        "id": format!("{at}/providers/Microsoft.Authorization/roleAssignments/{}-{}", &role[..4], &principal[..4]),
        "type": "microsoft.authorization/roleassignments",
        "properties": { "principalId": principal.to_ascii_uppercase(), "roleDefinitionId": format!("/subscriptions/s-1/providers/Microsoft.Authorization/roleDefinitions/{role}"), "scope": scope }
    })
}

fn at(scope: &str, id: &str) -> Value {
    role(scope, scope, id, CORE)
}

fn scopes(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| scope_prefix_for_subscription(id)).collect()
}

/// What is missing in `after` compared with `before`, as role and place.
fn missing(before: &[Value], after: &[Value]) -> Vec<String> {
    let kept = Kept { rights: rights_in(before, &own()), lost: Vec::new() };
    let scopes = scopes(&["s-1"]);
    let read = Read { rows: after, read_scopes: &scopes, judged: &scopes, chosen: None };
    compare(&kept, &rights_in(after, &own()), &read, &own()).0.into_iter().map(|(_, right)| format!("{} {}", right.role, right.name)).collect()
}

#[test]
fn only_a_role_that_is_really_gone_is_missing() {
    let (sub, group) = ("/subscriptions/s-1", "/subscriptions/s-1/resourceGroups/rg");
    let vault = format!("{group}/providers/Microsoft.KeyVault/vaults/kv");
    let places = [place(sub), place(group), place(&vault)];
    let with = |roles: &[Value]| [&places[..], roles].concat();

    let all = with(&[at(sub, READER), at(&format!("{vault}/secrets/a"), "4633458b-17de-408a-b874-0445c86b69e6")]);
    assert_eq!(missing(&all, &with(&[])).len(), 2);
    assert_eq!(missing(&all, &with(&[all[4].clone()])), [format!("{READER} name of s-1")]);
    assert!(missing(&all, &[places[0].clone(), places[1].clone(), all[3].clone()]).is_empty(), "the vault was deleted");
    assert!(missing(&with(&[at(group, READER)]), &with(&[at(sub, READER)])).is_empty(), "the subscription grants it");
    assert_eq!(missing(&with(&[at(sub, READER)]), &with(&[at(group, READER)])).len(), 1, "the group is less than before");
    assert!(missing(&with(&[role(sub, sub, READER, "22222222-2222-4222-8222-222222222222")]), &with(&[])).is_empty(), "somebody else");
    assert!(missing(&with(&[at(sub, "b24988ac-6180-42a0-ab88-20f7382dd24c")]), &with(&[])).is_empty(), "Contributor is not needed");
}

#[test]
fn a_subscription_that_was_not_read_as_a_whole_keeps_what_was_known() {
    let sub = "/subscriptions/s-1";
    let kept = Kept { rights: rights_in(&[place(sub), at(sub, READER)], &own()), lost: Vec::new() };
    let (read_scopes, none) = (scopes(&["s-1"]), BTreeSet::new());
    let rows = [place(sub)];
    let read = Read { rows: &rows, read_scopes: &read_scopes, judged: &none, chosen: None };
    let (missing, unread) = compare(&kept, &BTreeMap::new(), &read, &own());
    assert!(missing.is_empty());
    assert_eq!(unread, kept.rights);
}

#[test]
fn an_inherited_role_counts_for_each_subscription() {
    let group = "/providers/Microsoft.Management/managementGroups/corp";
    let mut row = role(group, group, READER, CORE);
    row["id"] = json!(format!("/subscriptions/s-1/inherited{}", row["id"].as_str().expect("id")));
    let rights = rights_in(&[place("/subscriptions/s-1"), row], &own());
    let (id, right) = rights.iter().next().expect("right");
    assert_eq!((right.scope.as_str(), right.name.as_str()), ("/subscriptions/s-1", "name of s-1"));
    assert!(super::super::inherited_roles::scope_of_inherited(&to_neutral_id(id)).is_some(), "{id}");
}

#[test]
fn many_places_are_one_message() {
    let right = |name: &str| Right { principal: CORE.into(), role: MONITORING.into(), scope: format!("/subscriptions/{name}"), name: name.into() };
    let (told, lost) = messages(&[right("a"), right("b"), right("c")], &own(), NOW);
    assert_eq!((told.len(), lost.len()), (1, 3));
    let (title, body) = told[0].korean.clone().expect("korean");
    assert_eq!(title, "FDAI의 Azure 권한이 사라짐: Monitoring Reader");
    assert_eq!(
        body,
        "FDAI의 Core 관리 ID가 a 외 2곳에서 Monitoring Reader 역할을 잃었습니다. 지표와 알림을 읽지 못합니다. \
         | 할 일: 일부러 회수한 것이 아니면 부족한 권한 목록에서 다시 주세요."
    );
    assert!(told[0].target.is_empty() && told[0].scope == "a");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_lost_role_is_told_once_and_ends_when_it_is_back() {
    with_temp_database(|db| async move {
        let round = |rows: Vec<Value>, ids: &'static [&'static str], at_ms: i64, answer: &'static str| {
            let config = db.config.clone();
            async move {
                let scopes = scopes(ids);
                let read = Read { rows: &rows, read_scopes: &scopes, judged: &scopes, chosen: None };
                let mut client = PgWireClient::connect(&config).await?;
                let ask = |_| async move { if answer == "200" { Ok(json!({})) } else { Err(format!("ARM HTTP {answer}: refused")) } };
                let told = judge(&mut client, &read, &own(), at_ms, ask).await?;
                Ok::<_, String>(told.into_iter().map(|one| format!("{} {}", one.severity, one.title)).collect::<Vec<_>>())
            }
        };
        let (one, two) = ("/subscriptions/s-1", "/subscriptions/s-2");
        let both = || vec![place(one), place(two), at(one, READER), at(one, MONITORING), at(two, READER)];
        let less = || vec![place(one), place(two), at(one, READER), at(two, READER)];
        let lost = |role: &str| vec![format!("high FDAI lost a role in Azure: {role}")];
        let back = |role: &str| vec![format!("resolved [FDAI RESOLVED] FDAI has its role in Azure again: {role}")];
        const ALL: &[&str] = &["s-1", "s-2"];

        assert!(round(both(), ALL, NOW, "404").await?.is_empty(), "the first read takes note");
        assert!(round(less(), ALL, NOW, "200").await?.is_empty(), "Resource Graph was late");
        assert_eq!(round(less(), ALL, NOW, "404").await?, lost("Monitoring Reader"));
        assert!(round(less(), ALL, NOW + 1, "404").await?.is_empty(), "told once");
        let stored = query(&db.config, "SELECT value->'lost'->0->>'role' FROM state_kv WHERE key = 'runtime:azure-inventory:own-rights:v1'").await;
        assert_eq!(stored, [["Monitoring Reader"]]);
        assert_eq!(round(both(), ALL, NOW + 2, "404").await?, back("Monitoring Reader"));

        let first = || vec![place(one), at(one, READER), at(one, MONITORING)];
        assert!(round(first(), &["s-1"], NOW + 3, "503").await?.is_empty(), "no answer says nothing");
        assert_eq!(round(first(), &["s-1"], NOW + 4, "403").await?, lost("Reader"));
        assert!(round(first(), &["s-1"], NOW + 5, "403").await?.is_empty(), "told once");
        assert_eq!(round(both(), ALL, NOW + 6, "403").await?, back("Reader"));
        assert!(round(first(), &["s-1"], NOW + 7, "404").await?.is_empty(), "the subscription was deleted");
        assert!(round(first(), &["s-1"], NOW + 8, "403").await?.is_empty(), "and is forgotten");
        // Nothing can be read any more.
        assert_eq!(round(vec![], &[], NOW + 9, "403").await?, lost("Reader"));
        TestResult::Ok(())
    })
    .await;
}
