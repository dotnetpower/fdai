// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Who may do what on a resource, and what one person, application or identity may do where.
//!
//! An assignment counts for a resource when it stands on it, above it or on a part of it. A model that
//! gets the assignments of several resources in one list mixes them up, so they are matched here.

use super::estate::{filter_sql, name_match_sql, NAME_SQL, OBSERVED_SQL};
use super::properties::asked_settings;
use super::*;
use crate::repos::governance::access_rights;
use std::collections::{BTreeMap, HashMap};

pub(super) const SOURCE: &str = "access";
/// Resources of one answer. Further ones are only counted.
const RESOURCES: usize = 4;
/// Principals listed for each resource and each kind of right.
const PRINCIPALS: usize = 25;
/// What decides on the data next to the roles, and whether the network lets anybody in.
const SETTINGS: [&str; 5] = ["enableRbacAuthorization", "accessPolicies", "allowSharedKeyAccess", "disableLocalAuth", "publicNetworkAccess"];

struct Asked {
    id: String,
    name: String,
    kind: String,
    /// The path in Azure, in small letters.
    path: String,
    settings: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Reach {
    Here,
    /// On something inside, such as one secret.
    Part(String),
    /// From a level above.
    Above(String),
}

fn text<'a>(right: &'a Value, key: &str) -> &'a str {
    right[key].as_str().unwrap_or_default()
}

/// How an assignment gets to a resource. `None`: it has nothing to do with it.
fn reach(asked: &Asked, right: &Value) -> Option<Reach> {
    // Each subscription lists what it inherits from its management groups, so the first part of the ID
    // says for which subscription an assignment was read.
    let read_for = |id: &str| id.split('/').next().unwrap_or_default().to_ascii_lowercase();
    if read_for(&asked.id) != read_for(text(right, "id")) {
        return None;
    }
    let scope = text(right, "scope").trim_end_matches('/');
    let at = scope.to_ascii_lowercase();
    if !at.starts_with("/subscriptions/") {
        return Some(Reach::Above(match scope.rsplit_once("/managementGroups/") {
            Some((_, group)) => format!("the management group {group}"),
            None => String::from("the whole directory"),
        }));
    }
    if at == asked.path {
        Some(Reach::Here)
    } else if asked.path.strip_prefix(&at).is_some_and(|rest| rest.starts_with('/')) {
        Some(Reach::Above(match at.matches('/').count() {
            2 => String::from("the subscription"),
            4 => format!("the resource group {}", scope.rsplit('/').next().unwrap_or_default()),
            _ => scope.rsplit('/').next().unwrap_or_default().to_string(),
        }))
    } else {
        at.strip_prefix(&asked.path).filter(|rest| rest.starts_with('/')).map(|rest| Reach::Part(scope[scope.len() - rest.len() + 1..].to_string()))
    }
}

/// Whether the role opens the data of the resource, such as the value of a secret or a blob.
fn opens_data(asked: &Asked, right: &Value) -> bool {
    let provider = asked.path.rsplit_once("/providers/").and_then(|(_, rest)| rest.split('/').next()).unwrap_or_default();
    right["data"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|action| {
        let action = action.to_ascii_lowercase();
        // In a key vault these show names and dates, never the value of a secret or a key.
        let names_only = action.starts_with("microsoft.keyvault/") && (action.ends_with("/read") || action.ends_with("/readmetadata/action"));
        !names_only && (provider.is_empty() || action.starts_with('*') || action.split('/').next() == Some(provider))
    })
}

fn who(right: &Value) -> String {
    let name = match (text(right, "state"), text(right, "who")) {
        ("named", name) => name.to_string(),
        ("missing", _) => String::from("deleted from the directory"),
        _ => String::from("name not readable"),
    };
    let sign_in = Some(text(right, "sign_in")).filter(|s| !s.is_empty() && *s != name).map(|s| format!(", {s}")).unwrap_or_default();
    format!("{name} ({}{sign_in}) [principal ID {}]", text(right, "kind"), text(right, "principal_id"))
}

/// One line for each principal, with all its roles of this kind.
fn lines_of(rights: &[(&Value, Reach)], result: &mut LookupResult) {
    let mut by_principal: BTreeMap<&str, BTreeMap<&str, BTreeSet<String>>> = BTreeMap::new();
    let mut names: HashMap<&str, &Value> = HashMap::new();
    for (right, reach) in rights {
        let id = text(right, "principal_id");
        names.insert(id, right);
        by_principal.entry(id).or_default().entry(text(right, "role")).or_default().insert(match reach {
            Reach::Here => String::from("this resource itself"),
            Reach::Part(part) => format!("only {part}"),
            Reach::Above(above) => format!("inherited from {above}"),
        });
    }
    for (id, roles) in by_principal.iter().take(PRINCIPALS) {
        let right = names[id];
        let roles: Vec<String> = roles.iter().map(|(role, at)| format!("{role}: {}", at.iter().cloned().collect::<Vec<_>>().join(", "))).collect();
        result.lines.push(format!("- {}: {}", who(right), roles.join("; ")));
        for key in ["who", "principal_id", "sign_in"] {
            result.identifier(text(right, key));
        }
    }
    if by_principal.len() > PRINCIPALS {
        result.lines.push(format!("- {} more are not listed. Say so.", by_principal.len() - PRINCIPALS));
    }
}

fn count(rights: &[(&Value, Reach)]) -> usize {
    rights.iter().map(|(r, _)| text(r, "principal_id")).collect::<BTreeSet<_>>().len()
}

/// Who gets to one resource. Returns how many principals. With `brief`, only those that open the data are named,
/// because the names of several resources do not fit into one answer.
fn of_resource(asked: &Asked, rights: &[Value], brief: bool, result: &mut LookupResult) -> usize {
    // Everything in a group or a subscription is a part of it. Those rights belong to the single resources.
    let whole = !asked.path.contains("/providers/");
    let (mut reaching, mut inside) = (Vec::new(), 0);
    for right in rights {
        match reach(asked, right) {
            None => {}
            Some(Reach::Part(_)) if whole => inside += 1,
            Some(reach) => reaching.push((right, reach)),
        }
    }
    let ids_of = |wanted: &dyn Fn(&Value) -> bool| -> BTreeSet<String> { reaching.iter().filter(|(r, _)| wanted(r)).map(|(r, _)| text(r, "principal_id").to_string()).collect() };
    let all = ids_of(&|_| true);
    let opening = ids_of(&|right| opens_data(asked, right));
    let managing = ids_of(&|right| right["power"].as_u64().unwrap_or(0) > 0);
    // Everybody stands in one list only, with all roles, so that the three numbers add up to the total.
    let (mut data, mut strong, mut other) = (Vec::new(), Vec::new(), Vec::new());
    for (right, reach) in reaching {
        let id = text(right, "principal_id");
        let list = if opening.contains(id) {
            &mut data
        } else if managing.contains(id) {
            &mut strong
        } else {
            &mut other
        };
        list.push((right, reach));
    }
    result.lines.push(format!("== {} ({}): {} principals have a role that reaches it. Each stands in one of the three lists below, with all its roles. ==", asked.name, asked.kind, all.len()));
    if !asked.settings.is_empty() {
        result.lines.push(format!("Settings: {}", asked.settings.join("; ")));
    }
    result.lines.push(format!("Their role opens its DATA, such as secrets, keys, blobs or messages: {}", count(&data)));
    lines_of(&data, result);
    result.lines.push(format!("Further ones that manage it or give rights to others, but whose roles do not open the data: {}", count(&strong)));
    if !brief {
        lines_of(&strong, result);
    }
    result.lines.push(format!("All others, whose roles only read or do one task: {}", count(&other)));
    if !brief {
        lines_of(&other, result);
    }
    if inside > 0 {
        result.lines.push(format!("{inside} further role assignments stand on single resources inside and are not listed."));
    }
    result.identifier(&asked.name);
    result.resource_ids.push(asked.id.clone());
    all.len()
}

/// Whether a name of the question is this principal.
fn is_principal(right: &Value, name: &str) -> bool {
    ["who", "sign_in", "principal_id"].iter().any(|key| !text(right, key).is_empty() && text(right, key).eq_ignore_ascii_case(name))
}

/// What the principals with these names may do. Returns how many assignments that are.
fn of_principals(names: &[String], rights: &[Value], result: &mut LookupResult) -> usize {
    let mut total = 0;
    for name in names {
        let held: BTreeSet<String> = rights
            .iter()
            .filter(|r| is_principal(r, name))
            .map(|r| format!("- {}: {} on {}{}", who(r), text(r, "role"), text(r, "scope"), if r["power"] == 2 { ", may give rights to others" } else { "" }))
            .collect();
        if held.is_empty() {
            continue;
        }
        total += held.len();
        result.identifier(name);
        result.lines.push(format!("== Roles that {name} holds: {} ==", held.len()));
        let more = held.len().saturating_sub(LISTED_ROWS);
        result.lines.extend(held.into_iter().take(LISTED_ROWS));
        if more > 0 {
            result.lines.push(format!("- {more} more are not listed. Say so."));
        }
    }
    total
}

/// Without a resource or a name: everybody who can give rights to others or change everything.
fn of_all(rights: &[Value], result: &mut LookupResult) -> usize {
    let strong: BTreeSet<String> =
        rights.iter().filter(|r| r["power"].as_u64().unwrap_or(0) > 0).map(|r| format!("- {}: {} on {}", who(r), text(r, "role"), text(r, "scope"))).collect();
    result.lines.push(format!("No resource and no person was named. These {} assignments let somebody change everything in their scope:", strong.len()));
    let more = strong.len().saturating_sub(LISTED_ROWS);
    let shown = strong.len();
    result.lines.extend(strong.into_iter().take(LISTED_ROWS));
    if more > 0 {
        result.lines.push(format!("- {more} more are not listed. Say so."));
    }
    shown
}

pub(super) async fn access(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let result = LookupResult::new(lookup, "who has which Azure role");
    // A type next to a name is the model's reading of it. The exact name decides.
    let condition = if !lookup.names.is_empty() {
        Some(format!("{}{}", name_match_sql(&lookup.names), filter_sql(&lookup.place())))
    } else if !lookup.types.is_empty() {
        Some(format!("true{}", filter_sql(&EvidenceLookup { states: Vec::new(), ..lookup.clone() })))
    } else if !lookup.resource_groups.is_empty() {
        Some(format!("lower(r.properties->>'type') = 'resource-group' AND lower(r.properties->>'name') IN ({}){}", sql_list(&lookup.resource_groups), subscription_sql(lookup, "r.id")))
    } else {
        None
    };
    let sql = format!(
        // fdai-ignore: fdai-ql/rust-sqli-format reason=the condition holds only constant text and quoted literals
        "SELECT r.id, {NAME_SQL}, COALESCE(r.properties->>'type', ''), COALESCE(r.properties->'properties'->>'providerRef', ''), \
           COALESCE((r.properties->'properties'->'properties')::text, '{{}}') FROM ontology_resource r \
         WHERE r.object_type = 'Resource' AND COALESCE(r.properties->>'type', '') NOT LIKE 'authorization.%' AND {} ORDER BY 2, 1",
        condition.as_deref().unwrap_or("false")
    );
    // An assignment that did not change keeps its old time, so the last full reading says how current they are.
    let observed = format!(
        "SELECT COALESCE((SELECT value->'lanes'->'arg_deep'->>'completed_at' FROM state_kv WHERE key = 'inventory-observer:latest-status' \
           AND value->'lanes'->'arg_deep'->>'status' = 'ok'), max({OBSERVED_SQL}), '') \
         FROM ontology_resource r WHERE r.object_type = 'Resource' AND r.properties->>'type' = 'authorization.role-assignment'"
    );
    let (found, rights, observed) = tokio::join!(db.query_single_readonly(&sql), access_rights::fetch_rights_with_names(db), db.query_single_readonly(&observed));
    let (Ok(found), Ok(rights)) = (found, rights) else { return result.failed() };
    let wanted: Vec<String> = SETTINGS.iter().map(ToString::to_string).collect();
    let resources: Vec<Asked> = found
        .rows
        .iter()
        .map(|row| Asked {
            id: cell_str(row, 0),
            name: cell_str(row, 1),
            kind: cell_str(row, 2),
            path: cell_str(row, 3).trim_end_matches('/').to_ascii_lowercase(),
            settings: asked_settings(&serde_json::from_str(&cell_str(row, 4)).unwrap_or_default(), &wanted),
        })
        .filter(|asked| !asked.path.is_empty())
        .collect();
    let mut result = report(result, &resources, &rights, lookup);
    result.observed_at = observed.ok().and_then(|read| read.rows.first().map(|row| cell_str(row, 0))).unwrap_or_default();
    result
}

fn report(mut result: LookupResult, resources: &[Asked], rights: &Value, lookup: &EvidenceLookup) -> LookupResult {
    // Each subscription lists its own rights and those that it inherits, so the row says for which one it was read.
    let of_place = EvidenceLookup { resource_groups: Vec::new(), ..lookup.place() };
    let rights: Vec<Value> = rights["items"].as_array().into_iter().flatten().filter(|r| is_in_place(&of_place, r["id"].as_str().unwrap_or(""))).cloned().collect();
    let rights = rights.as_slice();
    if rights.is_empty() {
        result.before_records = true;
        result.lines.push(String::from("No role assignment was collected yet. That is not zero: who has access is not known. Say so."));
        return result;
    }
    result.lines.push(String::from(
        "The assignments were matched to each resource exactly, so give each list only for its own resource and take its numbers as they are. Name people and applications first. Not recorded: the members of a group, rights that somebody can activate for a time (PIM), and who knows a key or password of the resource. Say this in one sentence. When enableRbacAuthorization is false or not set on a key vault, its access policies decide on the data and not the roles.",
    ));
    let mut total = 0;
    let brief = resources.len() > 1;
    for asked in resources.iter().take(RESOURCES) {
        total += of_resource(asked, rights, brief, &mut result);
    }
    if brief {
        result.lines.push(String::from("Several resources match, so the names in the second and third list are left out. Say that they come when one resource is named."));
    }
    if resources.len() > RESOURCES {
        let more: Vec<&str> = resources.iter().skip(RESOURCES).take(20).map(|r| r.name.as_str()).collect();
        result.lines.push(format!("{} more resources match and are not described: {}. Ask which one is meant.", resources.len() - RESOURCES, more.join(", ")));
    }
    total += of_principals(&lookup.names, rights, &mut result);
    if lookup.names.is_empty() && lookup.types.is_empty() && lookup.resource_groups.is_empty() {
        total += of_all(rights, &mut result);
    } else if total == 0 && resources.is_empty() {
        result.lines = vec![format!("No resource and no holder of a role is recorded with the name or type {}. A name can also be unreadable for FDAI. Say so.", target_text(lookup))];
    }
    result.total = i64::try_from(total).ok();
    result.listed = total;
    result
}

fn target_text(lookup: &EvidenceLookup) -> String {
    [&lookup.names, &lookup.types, &lookup.resource_groups].into_iter().flatten().cloned().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(scope: &str, name: &str) -> Asked {
        Asked {
            id: format!("{scope}/resource-group/rg-a/providers/microsoft.keyvault/vaults/{name}"),
            name: name.into(),
            kind: "secret-store".into(),
            path: format!("/subscriptions/{scope}/resourcegroups/rg-a/providers/microsoft.keyvault/vaults/{name}"),
            settings: vec!["enableRbacAuthorization=true".into()],
        }
    }

    fn right(read_for: &str, who: &str, role: &str, scope: &str, power: u8, data: &[&str]) -> Value {
        json!({ "id": format!("{read_for}/x/{who}/{role}"), "principal_id": format!("id-{who}"), "state": "named", "who": who, "kind": "User", "role": role, "scope": scope, "power": power, "data": data })
    }

    fn rights() -> Value {
        const SECRET: &[&str] = &["Microsoft.KeyVault/vaults/secrets/getSecret/action"];
        let at = |name: &str| format!("/subscriptions/s1/resourceGroups/RG-A/providers/Microsoft.KeyVault/vaults/{name}");
        json!({ "items": [
            right("s1", "app-a", "Key Vault Secrets User", &format!("{}/secrets/one", at("kv-a")), 0, SECRET),
            right("s1", "app-a", "Key Vault Secrets User", &format!("{}/secrets/two", at("kv-a")), 0, SECRET),
            right("s1", "app-b", "Key Vault Secrets User", &format!("{}/secrets/one", at("kv-a-2")), 0, SECRET),
            right("s1", "app-a", "Reader", "/subscriptions/s1", 0, &[]),
            right("s1", "kim", "Reader", "/subscriptions/s1", 0, &[]),
            right("s1", "kim", "Owner", "/subscriptions/s1", 2, &[]),
            right("s1", "lee", "Owner", "/providers/Microsoft.Management/managementGroups/top", 2, &[]),
            right("s2", "park", "Owner", "/providers/Microsoft.Management/managementGroups/other", 2, &[]),
            right("s1", "logs", "Log Reader", "/subscriptions/s1/resourceGroups/rg-a", 0, &["Microsoft.OperationalInsights/workspaces/x/action"]),
        ] })
    }

    fn ask(resources: &[Asked], names: &[&str]) -> LookupResult {
        let lookup = EvidenceLookup { source: SOURCE.into(), names: names.iter().map(ToString::to_string).collect(), ..EvidenceLookup::default() };
        report(LookupResult::new(&lookup, "x"), resources, &rights(), &lookup)
    }

    #[test]
    fn a_vault_gets_only_its_own_rights_and_what_it_inherits() {
        let found = ask(&[vault("s1", "kv-a")], &["kv-a"]);
        let all = found.lines.join("\n");
        assert_eq!(found.total, Some(4), "{all}");
        assert!(all.contains("opens its DATA, such as secrets, keys, blobs or messages: 1\n- app-a (User) [principal ID id-app-a]: Key Vault Secrets User: only secrets/one, only secrets/two; Reader: inherited from the subscription"), "{all}");
        // Nobody is counted twice.
        assert!(all.contains("do not open the data: 2\n") && all.contains("do one task: 1\n"), "{all}");
        assert!(all.contains("kim (User) [principal ID id-kim]: Owner: inherited from the subscription; Reader: inherited from the subscription"), "{all}");
        assert!(all.contains("Owner: inherited from the management group top"), "{all}");
        assert!(all.contains("Log Reader: inherited from the resource group rg-a"), "{all}");
        // Another vault whose name starts the same, and another subscription.
        assert!(!all.contains("app-b") && !all.contains("park"), "{all}");
    }

    #[test]
    fn several_vaults_name_only_who_opens_the_data() {
        let all = ask(&[vault("s1", "kv-a"), vault("s1", "kv-a-2")], &["kv-a", "kv-a-2"]).lines.join("\n");
        assert!(all.contains("- app-a (User)") && all.contains("- app-b (User)"), "{all}");
        assert!(all.contains("do not open the data: 2\n") && !all.contains("- kim (User)") && all.contains("when one resource is named"), "{all}");
    }

    #[test]
    fn a_person_is_found_by_name_and_an_unknown_name_is_told() {
        let kim = ask(&[], &["Kim"]);
        assert_eq!(kim.total, Some(2));
        assert!(kim.lines.join("\n").contains("Owner on /subscriptions/s1, may give rights to others"), "{:#?}", kim.lines);
        let nobody = ask(&[], &["choi"]);
        assert_eq!((nobody.total, nobody.lines.len()), (Some(0), 1), "{:#?}", nobody.lines);
        let all = ask(&[], &[]);
        assert_eq!(all.total, Some(3), "{:#?}", all.lines);
    }

    #[test]
    fn a_resource_group_does_not_list_the_rights_inside_it() {
        let group = Asked { id: "s1/resource-group/rg-a".into(), name: "rg-a".into(), kind: "resource-group".into(), path: "/subscriptions/s1/resourcegroups/rg-a".into(), settings: Vec::new() };
        let found = ask(&[group], &["rg-a"]);
        let all = found.lines.join("\n");
        assert!(all.contains("3 further role assignments stand on single resources inside") && !all.contains("secrets/one"), "{all}");
        assert!(all.contains("Log Reader: this resource itself"), "{all}");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_stored_assignments_answer_for_a_named_vault() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_access", &["kv-a secret-store", "right-a authorization.role-assignment"], &[]).await;
        graph
            .run(
                "UPDATE ontology_resource SET properties = properties || jsonb_build_object('properties', CASE id WHEN 'scope-1/kv-a' THEN \
                   '{\"providerRef\": \"/subscriptions/s/resourceGroups/g/providers/Microsoft.KeyVault/vaults/kv-a\", \"properties\": {\"enableRbacAuthorization\": true}}'::jsonb \
                 ELSE '{\"properties\": {\"principalId\": \"p1\", \"principalType\": \"User\", \"scope\": \"/subscriptions/s/resourceGroups/g\", \
                   \"fdaiObservedSettings\": {\"role_name\": \"Key Vault Reader\", \"role_actions\": [], \"role_data_actions\": [\"Microsoft.KeyVault/vaults/*/read\"]}}}'::jsonb END)",
            )
            .await;
        let lookup = EvidenceLookup { source: SOURCE.into(), names: vec!["KV-A".into()], ..EvidenceLookup::default() };
        let found = access(&graph.db, &lookup).await;
        graph.remove().await;
        let all = found.lines.join("\n");
        assert_eq!(found.total, Some(1), "{all}");
        assert!(all.contains("enableRbacAuthorization=true") && all.contains("DATA, such as secrets, keys, blobs or messages: 0\n") && all.contains("Key Vault Reader: inherited from the resource group g"), "{all}");
    }
}
