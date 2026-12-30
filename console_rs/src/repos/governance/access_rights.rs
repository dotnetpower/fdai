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
           COALESCE({P}#>>'{{fdaiObservedSettings,role_not_actions}}', '[]') \
         FROM ontology_resource \
         WHERE object_type = 'Resource' AND properties->>'type' = 'authorization.role-assignment' ORDER BY id"
    );
    // A managed identity is a resource itself, so its name is known without the directory.
    let identities = format!(
        "SELECT COALESCE({P}->>'principalId', ''), COALESCE(properties->>'name', '') FROM ontology_resource \
         WHERE object_type = 'Resource' AND properties->>'type' = 'managed-identity'"
    );
    let (assignments, identities) =
        tokio::try_join!(db.query_single_readonly(&assignments), db.query_single_readonly(&identities))?;
    let rows: Vec<[String; 9]> =
        assignments.rows.iter().map(|r| std::array::from_fn(|i| cell_str(r, i))).collect();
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
    Ok(describe(&rows, &known, &asked))
}

fn describe(rows: &[[String; 9]], known: &Names, asked: &Asked) -> Value {
    let items: Vec<Value> = rows
        .iter()
        .map(|[id, principal, recorded, role, role_id, scope, since, may, may_not]| {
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

    fn row(principal: &str, role: &str, may: &str, may_not: &str) -> [String; 9] {
        [
            &format!("scope-demo/{principal}/{role}"), principal, "ServicePrincipal", role, "/roleDefinitions/r1",
            "/subscriptions/s1", "2026-01-01T00:00:00Z", may, may_not,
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
