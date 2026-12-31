// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Who has which role on which scope, for the access rights in the relation picture.

use super::*;
use crate::directory_search::{Asked, Named, Names};
use std::future::Future;

/// Every read assignment, with the names that `names_of` knows for its principals. Names are part
/// of the answer only: the database keeps the object IDs that Azure returns with an assignment.
pub(crate) async fn fetch_rights<F, R>(db: &DbHandle, names_of: F) -> Result<Value, String>
where
    F: FnOnce(Vec<(String, String)>) -> R,
    R: Future<Output = Asked>,
{
    const P: &str = "properties->'properties'->'properties'";
    let assignments = format!(
        "SELECT id, COALESCE({P}->>'principalId', ''), COALESCE({P}->>'principalType', ''), \
           COALESCE({P}#>>'{{fdaiObservedSettings,role_name}}', ''), COALESCE({P}->>'roleDefinitionId', ''), \
           COALESCE({P}->>'scope', ''), COALESCE({P}->>'createdOn', ''), \
           COALESCE({P}#>>'{{fdaiObservedSettings,role_actions}}', '[]'), \
           COALESCE({P}#>>'{{fdaiObservedSettings,role_not_actions}}', '[]'), \
           COALESCE({P}#>>'{{fdaiObservedSettings,role_data_actions}}', '[]') \
         FROM ontology_resource \
         WHERE object_type = 'Resource' AND properties->>'type' = 'authorization.role-assignment' ORDER BY id"
    );
    // A managed identity is a resource itself, so its name is known without the directory.
    let identities = format!(
        "SELECT COALESCE({P}->>'principalId', ''), COALESCE(properties->>'name', ''), id FROM ontology_resource \
         WHERE object_type = 'Resource' AND properties->>'type' = 'managed-identity'"
    );
    let (assignments, identities) =
        tokio::try_join!(db.query_single_readonly(&assignments), db.query_single_readonly(&identities))?;
    let rows: Vec<[String; 10]> =
        assignments.rows.iter().map(|r| std::array::from_fn(|i| cell_str(r, i))).collect();
    // The resource that has the rights of a principal, so that a screen can lead from one to the other.
    let holders: HashMap<String, String> = identities
        .rows
        .iter()
        .map(|r| (cell_str(r, 0).to_ascii_lowercase(), cell_str(r, 2)))
        .filter(|(principal, _)| !principal.is_empty())
        .collect();
    let known: Names = identities
        .rows
        .iter()
        .map(|r| (cell_str(r, 0).to_ascii_lowercase(), cell_str(r, 1)))
        .filter(|(id, name)| !id.is_empty() && !name.is_empty())
        .map(|(id, name)| (id, Named { name, kind: "ManagedIdentity".into(), ..Named::default() }))
        .collect();
    let mut ids: Vec<(String, String)> = rows.iter().map(|r| (r[1].to_ascii_lowercase(), r[2].clone())).collect();
    ids.sort_unstable();
    ids.dedup();
    let asked = if ids.is_empty() { Asked::default() } else { names_of(ids).await };
    let mut answer = describe(&rows, &known, &asked);
    for item in answer["items"].as_array_mut().into_iter().flatten() {
        let principal = item["principal_id"].as_str().unwrap_or_default().to_ascii_lowercase();
        if let Some(holder) = holders.get(&principal) {
            item["holder"] = json!(holder);
        }
    }
    Ok(answer)
}

/// [`fetch_rights`] with the names that the Console may read by itself.
pub(crate) async fn fetch_rights_with_names(db: &DbHandle) -> Result<Value, String> {
    fetch_rights(db, |ids| async move {
        crate::directory_search::names_of(crate::trust_easy_auth_from_env(), &ids).await
    })
    .await
}

/// Whether `id` is the assignment itself or the principal that has it.
pub(crate) fn is_of(right: &Value, id: &str) -> bool {
    let text = |key: &str| right[key].as_str().unwrap_or_default();
    text("principal_id").eq_ignore_ascii_case(id)
        || text("id").rsplit('/').next().is_some_and(|last| last.eq_ignore_ascii_case(id))
}

/// One right in words for an answer: who, which role, and where. The ID stays a detail at the end.
pub(crate) fn phrase(right: &Value) -> String {
    let text = |key: &str| right[key].as_str().unwrap_or_default();
    let who = match (text("state"), text("who")) {
        ("named", who) => who.to_string(),
        ("missing", _) => String::from("a principal that the directory no longer holds"),
        _ => String::from("a principal whose name could not be read"),
    };
    let power = match right["power"].as_u64() {
        Some(2) => ", may give rights to others",
        Some(1) => ", may change every resource there",
        _ => "",
    };
    format!(
        "{who} ({}) has the role {} on {}{power} [principal ID {}]",
        text("kind"), text("role"), if text("scope").is_empty() { "a scope that was not read" } else { text("scope") }, text("principal_id")
    )
}

fn describe(rows: &[[String; 10]], known: &Names, asked: &Asked) -> Value {
    let items: Vec<Value> = rows
        .iter()
        .map(|[id, principal, recorded, role, role_id, scope, since, may, may_not, data]| {
            let key = principal.to_ascii_lowercase();
            let found = asked.names.get(&key);
            let named = found.filter(|n| !n.name.is_empty()).or_else(|| known.get(&key));
            // "missing" is said only when the directory was asked and does not hold the ID.
            let state = match named {
                Some(_) => "named",
                None if asked.absent.contains(&key) => "missing",
                None => "unread",
            };
            let kind = [named, found].into_iter().flatten().map(|n| n.kind.as_str()).find(|k| !k.is_empty());
            let role = if role.is_empty() { role_id.rsplit('/').next().unwrap_or_default() } else { role };
            json!({
                "id": id, "principal_id": principal, "state": state, "role": role, "scope": scope,
                "who": named.map(|n| n.name.as_str()).unwrap_or_default(),
                "sign_in": named.map(|n| n.sign_in.as_str()).unwrap_or_default(),
                "kind": kind.unwrap_or(recorded),
                "since": since, "power": power(may, may_not),
                // What the role opens besides the settings, such as the values of secrets.
                "data": serde_json::from_str::<Vec<String>>(data).unwrap_or_default(),
            })
        })
        .collect();
    json!({
        "measurement_status": "measured", "total": items.len(), "items": items,
        "names": if asked.why.is_empty() { "ok" } else { asked.why }, "needs": asked.needs,
    })
}

/// 2: may give rights to others. 1: may change every resource. 0: anything less.
fn power(may: &str, may_not: &str) -> u8 {
    let list = |text: &str| {
        serde_json::from_str::<Vec<String>>(text)
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.to_ascii_lowercase())
            .collect::<Vec<_>>()
    };
    let (may, may_not) = (list(may), list(may_not));
    let any = |list: &[String], of: &[&str]| list.iter().any(|a| of.contains(&a.as_str()));
    const GIVE: &[&str] = &[
        "microsoft.authorization/*",
        "microsoft.authorization/*/write",
        "microsoft.authorization/roleassignments/*",
        "microsoft.authorization/roleassignments/write",
    ];
    if any(&may, GIVE) || (any(&may, &["*"]) && !any(&may_not, GIVE)) {
        2
    } else {
        u8::from(any(&may, &["*"]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(principal: &str, role: &str, may: &str, may_not: &str) -> [String; 10] {
        [
            &format!("scope-demo/{principal}/{role}"), principal, "ServicePrincipal", role, "/roleDefinitions/r1",
            "/subscriptions/s1", "2026-01-01T00:00:00Z", may, may_not, "[]",
        ]
        .map(String::from)
    }

    fn who(name: &str, kind: &str) -> Named {
        Named { name: name.into(), kind: kind.into(), ..Named::default() }
    }

    #[test]
    fn a_right_says_who_and_never_calls_an_unread_name_deleted() {
        let rows = [
            row("P1", "Reader", "[\"*/read\"]", "[]"),
            row("p2", "Reader", "[]", "[]"),
            row("p3", "", "[]", "[]"),
            row("p4", "Reader", "[]", "[]"),
        ];
        let known = Names::from([("p2".into(), who("id-shop", "ManagedIdentity"))]);
        let names = Names::from([("p1".into(), who("Kim", "User")), ("p3".into(), who("", "Group"))]);
        let asked = Asked { names, absent: ["p4".to_string()].into(), ..Asked::default() };
        let answer = describe(&rows, &known, &asked);
        let get = |i: usize, key: &str| answer["items"][i][key].as_str().unwrap().to_string();
        assert_eq!((get(0, "who"), get(0, "kind"), get(0, "state")), ("Kim".into(), "User".into(), "named".into()));
        assert_eq!((get(1, "who"), get(1, "state")), ("id-shop".into(), "named".into()));
        assert_eq!((get(2, "kind"), get(2, "state"), get(2, "role")), ("Group".into(), "unread".into(), "r1".into()));
        assert_eq!(get(3, "state"), "missing");

        let refused = describe(&rows, &known, &Asked { why: "denied", needs: vec!["Application.Read.All"], ..Asked::default() });
        assert_eq!(refused["names"], "denied");
        assert_eq!(refused["items"][3]["state"], "unread");
        assert_eq!(refused["items"][1]["who"], "id-shop");
    }

    #[test]
    fn a_right_in_words_starts_with_the_name_and_keeps_the_id_for_the_end() {
        let right = serde_json::json!({ "state": "named", "who": "id-shop", "kind": "ManagedIdentity", "role": "Reader", "scope": "/subscriptions/s1", "power": 0, "principal_id": "p2" });
        assert_eq!(phrase(&right), "id-shop (ManagedIdentity) has the role Reader on /subscriptions/s1 [principal ID p2]");
        let unread = serde_json::json!({ "state": "unread", "who": "", "kind": "User", "role": "Owner", "scope": "", "power": 2, "principal_id": "p1" });
        let text = phrase(&unread);
        assert!(text.starts_with("a principal whose name could not be read (User) has the role Owner on a scope that was not read, may give rights"), "{text}");
    }

    #[test]
    fn power_follows_the_actions_and_not_the_name_of_the_role() {
        let contributor = r#"["Microsoft.Authorization/*/Delete","Microsoft.Authorization/*/Write"]"#;
        assert_eq!(power(r#"["*"]"#, "[]"), 2);
        assert_eq!(power(r#"["*/read","Microsoft.Authorization/*"]"#, "[]"), 2);
        assert_eq!(power(r#"["Microsoft.Authorization/roleAssignments/write"]"#, "[]"), 2);
        assert_eq!(power(r#"["*"]"#, contributor), 1);
        assert_eq!(power(r#"["*/read"]"#, "[]"), 0);
        assert_eq!(power("not json", ""), 0);
    }
}
