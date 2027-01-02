// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn a_choice_only_takes_places_away() {
    let place = |id: &str, groups: &[&str]| ReadScope { subscription: id.into(), name: id.into(), groups: groups.iter().map(ToString::to_string).collect() };
    let all = || vec![place("A", &[]), place("b", &["rg-1", "rg-2"])];
    let texts = |items: &[&str]| items.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(within_choice(all(), &[], &[]), all());
    assert_eq!(within_choice(all(), &texts(&["a"]), &[]), [place("A", &[])]);
    assert_eq!(within_choice(all(), &[], &texts(&["RG-1", "rg-9"])), [place("A", &["RG-1", "rg-9"]), place("b", &["RG-1"])]);
    assert!(within_choice(all(), &texts(&["b"]), &texts(&["rg-9"])).is_empty());
    assert!(within_choice(all(), &texts(&["c"]), &[]).is_empty());
}

#[test]
fn the_steps_of_one_operation_count_once_with_its_result() {
    let event = |correlation: &str, status: &str, time: &str| json!({
        "correlationId": correlation, "status": {"value": status}, "eventTimestamp": time, "caller": "ann",
        "operationName": {"value": "Microsoft.Compute/virtualMachines/start/action"},
        "resourceId": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-a", "properties": {"statusMessage": "no capacity"}});
    let events = [
        event("1", "Succeeded", "2026-12-28T01:01:00.1Z"), event("1", "Started", "2026-12-28T01:00:00Z"),
        event("2", "Succeeded", "2026-12-28T03:00:00Z"), event("3", "Failed", "2026-12-28T02:00:00Z"),
    ];
    let rows = operations(&events, false);
    assert_eq!((rows.len(), &rows[0]["result"], &rows[0]["times"]), (2, &json!("Failed"), &json!(1)));
    assert_eq!((&rows[1]["times"], &rows[1]["first"], &rows[1]["target"]), (&json!(2), &json!("2026-12-28T01:01:00Z"), &json!("rg/vm-a")));
    assert_eq!(operations(&events, true).len(), 1);
}

#[test]
fn what_is_still_off_comes_first() {
    let row = |operation: &str, target: &str, last: &str| json!({"operation": format!("Microsoft.Compute/virtualMachines/{operation}/action"), "target": target,
        "result": "Succeeded", "by": "ann", "times": 1, "first": last, "last": last});
    let mut rows = vec![row("deallocate", "rg/vm-a", "2026-12-28T01:00:00Z"), row("deallocate", "rg/vm-b", "2026-12-28T01:00:00Z"), row("start", "RG/VM-A", "2026-12-28T02:00:00Z")];
    mark_still_off(&mut rows);
    assert_eq!((&rows[0]["now"], &rows[1]["now"], &rows[2]["now"]), (&Value::Null, &json!(STILL_OFF), &Value::Null));
    // More than fits: thousands of newer restarts do not push it out.
    rows.extend((0..900).map(|n| row("restart", &format!("rg-{n}/{}", "x".repeat(60)), "2026-12-28T05:00:00Z")));
    let lines = activity_lines(&rows);
    assert!(lines[1].contains("rg/vm-b") && lines[1].contains(STILL_OFF), "{}", lines[1]);
}

#[test]
fn the_previous_revision_stands_second() {
    let row = |n: usize| json!({"name": format!("app--{n}"), "properties": {"createdTime": format!("2026-12-{n:02}T00:00:00+00:00"), "active": n == 12, "template": {"containers": [{"name": "x".repeat(900)}]}}});
    let rows = newest_first(&(1..=12).map(row).collect::<Vec<_>>());
    let (lines, shown) = row_lines(&rows, MAX_CHARS);
    assert!(shown == 12 && lines[1].contains("app--11") && !lines[1].contains("containers"), "{}", lines[1]);
    assert!(newest_first(&[row(1), row(2)])[1]["properties"]["template"].is_object());
}

#[test]
fn costs_are_summed_ranked_and_shared_out() {
    let answer = json!({"properties": {"columns": [{"name": "Cost"}, {"name": "ResourceGroupName"}, {"name": "Currency"}],
        "rows": [[1.0, "rg-a", "USD"], [2.0, "rg-b", "USD"], [1.0, "rg-a", "USD"]]}});
    let mut sums = BTreeMap::new();
    for (name, currency, amount) in cost_rows(&answer, "ResourceGroupName") {
        *sums.entry((currency, name)).or_default() += amount * if amount > 1.5 { 3.0 } else { 1.0 };
    }
    assert_eq!(cost_lines(&sums, "ResourceGroupName"), ["total 8.00 USD in 2 groups", "1 rg-b | 6.00 USD | 75.0%", "2 rg-a | 2.00 USD | 25.0%"]);
}

#[test]
fn overlaps_and_broken_peerings_are_found_here() {
    let network = |name: &str, space: &str, peerings: Value| json!({"id": name, "name": name, "resourceGroup": "rg", "location": "krc", "spaces": [space],
        "subnets": [{"properties": {"addressPrefix": space.replace("/16", "/24")}}], "peerings": peerings});
    let peering = json!([{"properties": {"peeringState": "Disconnected", "remoteVirtualNetwork": {"id": "B"}}}]);
    let lines = network_lines(&[network("a", "10.0.0.0/16", peering), network("b", "10.0.4.0/24", json!([])), network("c", "10.1.0.0/16", json!([]))], &[]);
    assert_eq!(lines[0], "3 networks, 1 peerings of which 1 are not in order, 1 overlaps of address spaces");
    assert_eq!(lines[1], "overlap a (rg) 10.0.0.0/16 with b (rg) 10.0.4.0/24");
    assert_eq!(lines[2], "peering a (rg) to b (rg) | Disconnected");
    assert!(lines[3].contains("65280 addresses free"), "{}", lines[3]);
    let one = network_lines(&[network("a", "10.0.0.0/16", json!([])), network("c", "10.1.0.0/16", json!([]))], &["A"]);
    assert!(one.iter().any(|l| l.contains("| 10.0.0.0/24 |")) && !one.iter().any(|l| l.contains("network c")), "{one:?}");
    assert!(one.last().is_some_and(|l| l.starts_with("free ranges of a: 10.0.128.0/17, 10.0.64.0/18")), "{one:?}");
    assert_eq!(free_blocks(&["10.0.0.0/24".into()], &["10.0.0.0/27".into(), "10.0.0.64/26".into()]), ["10.0.0.128/25", "10.0.0.32/27"]);
    assert_eq!((block("0.0.0.0/0"), block("10.0.0.0/33"), block("x/8")), (Some((0, u32::MAX)), None, None));
}

#[test]
fn a_group_tells_what_was_not_read() {
    let place = json!({"name": "rg", "location": "krc", "subscriptionId": "s", "tags": ""});
    let vm = json!({"name": "vm-a", "type": "microsoft.compute/virtualmachines"});
    let policy = json!({"name": "x", "properties": {"displayName": "Deny public", "enforcementMode": "Default"}});
    let lines = group_lines(&place, &Ok(vec![vm]), &Ok(Vec::new()), &Err(String::from("HTTP 403")));
    assert_eq!(lines[0], "resource group rg | exists | location krc | subscription s");
    assert!(lines[1] == "locks: none, this was read completely" && lines[2].contains("NOT READ, HTTP 403"), "{lines:?}");
    assert_eq!(lines[3], "resources: 1. microsoft.compute/virtualmachines 1: vm-a");
    assert!(group_lines(&place, &Ok(Vec::new()), &Ok(Vec::new()), &Ok(vec![policy]))[2].contains("above: 1. Deny public. Whether"));
}

#[test]
fn a_way_out_that_is_switched_off_is_seen() {
    let network = |name: &str, table: &str| json!({"name": name, "resourceGroup": "rg", "subnets": [{"properties": {"routeTable": {"id": table}}}]});
    let networks = [network("a", "/T1"), network("b", "/t2"), network("c", "")];
    let routes = [json!({"id": "/t1", "prefix": "0.0.0.0/0", "hop": "10.0.0.9"}), json!({"id": "/t2", "prefix": "0.0.0.0/0", "hop": "10.1.0.4"})];
    let nic = "/s/providers/microsoft.network/networkinterfaces/nic";
    let holders = [
        json!({"id": "/lb", "name": "lb", "resourceGroup": "hub", "type": "microsoft.network/loadbalancers", "address": "10.0.0.9", "pools": format!("[{{\"id\":\"{nic}/ipconfigurations/one\"}}]")}),
        json!({"id": nic, "name": "nic", "resourceGroup": "hub", "type": "microsoft.network/networkinterfaces", "address": "10.0.0.5", "machine": "/vm"}),
        json!({"id": "/fw", "name": "fw", "resourceGroup": "hub", "type": "microsoft.network/azurefirewalls", "address": "10.1.0.4"}),
    ];
    let vm = |power: &str| [json!({"id": "/vm", "name": "gate", "resourceGroup": "hub", "power": power})];
    let lines = way_out_lines(&networks, &[], &routes, &holders, &vm("PowerState/deallocated"));
    assert!(lines[0].starts_with("BROKEN NOW, way out: 0.0.0.0/0 goes to 10.0.0.9, which is loadbalancer lb (hub), behind it VM gate (hub) is PowerState/deallocated"), "{lines:?}");
    assert!(lines[1].starts_with("way out") && lines[1].contains("azurefirewall fw (hub) | used by 1 networks: b"), "{lines:?}");
    let running = way_out_lines(&networks, &["A"], &routes, &holders, &vm("PowerState/running"));
    assert!(running.len() == 1 && !running[0].contains("BROKEN"), "{running:?}");
}

#[test]
fn a_list_of_quotas_is_complete_and_short() {
    let row = |name: &str, now: i64, limit: i64| json!({"name": {"value": name, "localizedValue": name}, "currentValue": now, "limit": limit});
    let lines = quota_lines(&[row("A", 0, 10), row("B", 16, 100), row("C", 0, 10), row("D", 0, 0)]).expect("quotas");
    assert_eq!(lines, ["B: 16 of 100 used, 84 left", "nothing used, all 10 left: A, C", "limit 0, none can be created: D"]);
    assert_eq!(quota_lines(&[json!({"name": "x"})]), None);
}

#[test]
fn the_last_month_is_given_in_days() {
    // 2026-03-01T00:00:10Z
    assert_eq!(last_month(1_772_323_210), ("2026-02-01T00:00:00Z".into(), "2026-02-28T23:59:59Z".into()));
}

#[test]
fn an_error_says_where_the_query_is_wrong() {
    let query = "resources\n| extend kind = tolower(type)";
    let why = r#"ARM HTTP 400 Bad Request: {"error":{"code":"BadRequest","message":"Please provide below info","details":[{"code":"InvalidQuery","message":"Query is invalid."},
        {"code":"ParserFailure","message":"ParserFailure","additionalProperties":{"characterPositionInLine":14,"line":2,"token":"="}}]}}"#;
    assert_eq!(plain_error(why, query), "the query is not valid. ParserFailure at '=' near: | extend kind = tolower(type)");
    assert_eq!(plain_error(r#"HTTP 404: {"error":{"code":"ResourceGroupNotFound","message":"rg-x could not be found."}}"#, ""), "ResourceGroupNotFound: rg-x could not be found.");
    assert_eq!(plain_error("no answer in time", ""), "no answer in time");
    let lost = r#"HTTP 400: {"error":{"code":"BadRequest","details":[{"code":"InvalidQuery","message":"Query is invalid."},{"code":"Operator_FailedToResolveEntity","message":"'join' operator: Failed to resolve column named 'rid'"}]}}"#;
    let said = plain_error(lost, "resources");
    assert!(said.contains("column named 'rid'. A column behind on must exist") && said.len() < 500, "{said}");
}

#[test]
fn a_long_history_shows_what_matters_and_counts_the_rest() {
    let row = |operation: &str, target: String, last: &str| json!({"operation": operation, "target": target, "result": "Succeeded", "by": "ann", "times": 1,
        "first": last, "last": last, "why": ""});
    let mut rows: Vec<Value> = (0..400).map(|i| row("Microsoft.App/containerApps/listSecrets/action", format!("rg-{}/app-{i}", i % 7), "2026-12-28T10:00:00Z")).collect();
    rows.extend((0..9).map(|i| row("Microsoft.Compute/disks/delete", format!("rg-x/disk-{i}"), "2026-12-28T09:00:00Z")));
    rows.push(row("Microsoft.Compute/virtualMachines/deallocate/action", String::from("rg-hub/vm-hub"), "2026-12-28T08:00:00Z"));
    let lines = activity_lines(&rows);
    assert!(lines[1].contains("rg-hub/vm-hub"), "{}", lines[1]);
    assert!(lines[2].contains("disk-0") && lines[2].contains("and 6 more") && lines[2].contains("times: 9"), "{}", lines[2]);
    assert_eq!(lines[3], "all other 400 operations, counted by group and person:");
    assert_eq!(lines.len(), 4 + 7);
}

#[test]
fn each_holder_of_a_role_counts_once_with_its_widest_right_first() {
    let assignment = |id: &str, role: &str, who: &str, scope: &str| json!({"id": id, "properties": {"roleDefinitionId": format!("/x/{role}"), "principalId": who, "principalType": "User", "scope": scope, "createdOn": "2026-08-24T05:49:57Z"}});
    let all = [
        assignment("1", "r-c", "bob", "/subscriptions/s/resourceGroups/rg-a"), assignment("2", "r-c", "bob", "/subscriptions/s/resourceGroups/rg-b"),
        assignment("3", "r-o", "ann", "/providers/Microsoft.Management/managementGroups/mg"), assignment("3", "r-o", "ann", "/providers/Microsoft.Management/managementGroups/mg"),
        assignment("4", "r-r", "eve", "/subscriptions/s"),
    ];
    let roles = [("r-o", "Owner"), ("r-c", "Contributor"), ("r-r", "Reader")].map(|(a, b)| (a.to_string(), b.to_string())).into();
    let holders = [(String::from("bob"), String::from("identity of app"))].into();
    let lines = access_lines(&all, &roles, &holders, &["owner", "Contributor"]);
    assert!(lines[0].starts_with("4 role assignments") && lines[0].contains("Contributor 2, Owner 1, Reader 1"), "{}", lines[0]);
    assert!(lines[1].starts_with("holders below, each counted once where its right is widest: Owner 1 on a management group, Contributor 1 on a resource group. ") && lines[1].contains("holds for every subscription"), "{}", lines[1]);
    assert_eq!(lines[2], "Owner | User ann | name only in Microsoft Entra ID | on management group mg | newest from 2026-08-24");
    assert_eq!(lines[3], "Contributor | User bob | identity of app | on resource group rg-a, resource group rg-b | newest from 2026-08-24");
    assert_eq!(lines.len(), 4);
}

#[test]
fn an_end_date_comes_first_and_none_is_told_too() {
    let undated = [(String::from("secrets of vault v"), vec![String::from("a"), String::from("b")])].into();
    let lines = expiry_lines(vec![(String::from("2027-02-01"), String::from("late")), (String::from("2026-12-01"), String::from("over"))], &undated, "2026-12-29");
    assert_eq!(lines, ["2 with an end date, of which 1 already ended; 2 without an end date", "ends 2026-12-01 | over", "ends 2027-02-01 | late", "no end date | secrets of vault v | 2 | a, b"]);
}

#[tokio::test]
async fn nobody_reads_without_signing_in() {
    let answer = handle_azure_read(State(AzureInventoryObserverState::from_env()), HeaderMap::new(), Json(Asked::default())).await;
    assert!(matches!(answer.status().as_u16(), 401 | 403), "{}", answer.status());
}

/// Reads the real Azure with the signed-in developer. Set `FDAI_AZURE_READ_ASK` to the request.
#[tokio::test]
#[ignore = "needs a database and an Azure sign-in"]
async fn a_real_azure_answers() {
    let Ok(ask) = std::env::var("FDAI_AZURE_READ_ASK") else {
        println!("skipped: FDAI_AZURE_READ_ASK is not set");
        return;
    };
    let asked: Asked = serde_json::from_str(&ask).expect("json");
    let found = read_all(&AzureInventoryObserverState::from_env(), &asked, None).await;
    println!("{}", serde_json::to_string_pretty(&found.expect("read")).expect("json"));
}

#[test]
fn each_caller_gets_one_line_with_its_work() {
    let row = |by: &str, operation: &str, target: &str, result: &str, times: u64, last: &str| json!({"by": by, "operation": operation, "target": target, "result": result, "times": times, "last": last});
    let lines = callers(&[
        row("robot", "Microsoft.App/containerApps/write", "rg-a/app", "Succeeded", 5, "2026-12-28T01:00:00Z"),
        row("robot", "Microsoft.App/containerApps/delete", "rg-b/app", "Failed", 2, "2026-12-28T03:00:00Z"),
        row("person", "Microsoft.Compute/virtualMachines/start/action", "rg-a/vm", "Succeeded", 1, "2026-12-28T02:00:00Z"),
    ]);
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("robot | writes 5, deletes 2, other actions 0, failed 2 | last 2026-12-28T03:00:00Z | in 2 places, most in: rg-a 5, rg-b 2"), "{}", lines[0]);
    assert!(lines[1].starts_with("person | writes 0, deletes 0, other actions 1, failed 0"), "{}", lines[1]);
}

#[test]
fn a_month_is_compared_with_the_same_days_of_the_month_before() {
    let at = |text: &str| fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(text).unwrap().unsigned_abs();
    let [this, before, whole] = months(at("2026-12-10T06:00:00Z"));
    assert_eq!((this.0.as_str(), before.0.as_str(), before.1.as_str()), ("2026-12-01T00:00:00Z", "2026-11-01T00:00:00Z", "2026-11-10T06:00:00Z"));
    assert_eq!(whole.1, "2026-11-30T23:59:59Z");
    // The 31st has no partner in a month of 30 days.
    assert_eq!(months(at("2026-12-31T06:00:00Z"))[1].1, "2026-11-30T23:59:59Z");

    let of = |rows: &[(&str, f64)]| rows.iter().map(|(name, sum)| ((String::from("USD"), (*name).to_string()), *sum)).collect::<CostSums>();
    let (this, before, whole) = (of(&[("Models", 100.0), ("Machines", 50.0)]), of(&[("Machines", 80.0), ("Models", 10.0)]), of(&[("Machines", 90.0), ("Models", 12.0)]));
    let lines = change_lines(&this, &before, Some(&whole), ("this month", "same days of last month"));
    assert!(lines[0].contains("this month 150.00 USD, same days of last month 90.00 USD, change +60.00 USD; the whole last month 102.00 USD"), "{}", lines[0]);
    assert_eq!(lines[1], "Models | this month 100.00 | same days of last month 10.00 | change +90.00 USD (+900%)");
    assert!(lines[2].starts_with("Machines") && lines[2].ends_with("change -30.00 USD (-38%)"), "{}", lines[2]);

    let [week, earlier] = days_and_before(at("2026-12-30T06:00:00Z"), 7);
    assert_eq!((week.0.as_str(), week.1.as_str()), ("2026-12-22T00:00:00Z", "2026-12-28T23:59:59Z"));
    assert_eq!((earlier.0.as_str(), earlier.1.as_str()), ("2026-12-15T00:00:00Z", "2026-12-21T23:59:59Z"));
    let lines = change_lines(&this, &before, None, ("these days", "the days before"));
    assert_eq!(lines[0], "all together: these days 150.00 USD, the days before 90.00 USD, change +60.00 USD");
    assert!(comparable(&[&Vec::new()]).is_ok() && comparable(&[&Vec::new(), &vec![String::from("x was not read")]]).is_err());
}

#[test]
fn costs_by_group_and_by_service_are_one_question_within_an_hour() {
    let ask = |by: &str, to: &str| cost_key(&json!({"dataset": {"grouping": cost_groupings(by)}, "timePeriod": {"from": "2026-12-01T00:00:00Z", "to": to}}));
    assert_eq!(ask("ResourceGroupName", "2026-12-30T04:01:00Z"), ask("ServiceName", "2026-12-30T04:59:00Z"));
    assert_ne!(ask("ServiceName", "2026-12-30T04:01:00Z"), ask("ServiceName", "2026-12-30T05:01:00Z"));
    assert_ne!(ask("ServiceName", "2026-12-30T04:01:00Z"), ask("ResourceId", "2026-12-30T04:01:00Z"));
    assert_eq!(cost_key(&json!({"timeframe": "MonthToDate"})), cost_key(&json!({"timeframe": "MonthToDate"})));
    let answer = json!({"properties": {"columns": [{"name": "Cost"}, {"name": "ResourceGroupName"}, {"name": "ServiceName"}, {"name": "Currency"}],
        "rows": [[2.0, "rg-a", "VM", "USD"], [3.0, "rg-a", "Disk", "USD"]]}});
    assert_eq!(cost_rows(&answer, "ResourceGroupName").iter().map(|row| row.2).sum::<f64>(), 5.0);
    assert_eq!(cost_rows(&answer, "ServiceName")[1].0, "Disk");
    let sums = CostSums::from([((String::from("USD"), String::new()), 5.0)]);
    assert!(cost_lines(&sums, "ResourceGroupName")[1].starts_with("1 (in no resource group") && cost_lines(&sums, "ServiceName")[1].starts_with("1 (without a name)"));
}

#[test]
fn versions_of_kubernetes_are_one_line_each_without_their_upgrades() {
    let one = |version: &str, plans: &[&str], patches: &[&str]| json!({"version": version, "capabilities": {"supportPlan": plans}, "isDefault": version == "1.35",
        "patchVersions": patches.iter().map(|p| ((*p).to_string(), json!({"upgrades": ["9.9.9"]}))).collect::<serde_json::Map<_, _>>()});
    let lines = version_lines(&json!({"values": [one("1.9", &["AKSLongTermSupport"], &["1.9.2", "1.9.10"]), one("1.35", &["KubernetesOfficial", "AKSLongTermSupport"], &["1.35.1"])]})).unwrap();
    assert_eq!(lines, ["1.35 | support plans KubernetesOfficial and AKSLongTermSupport, default for new clusters | patches, newest first: 1.35.1",
        "1.9 | support plans AKSLongTermSupport | patches, newest first: 1.9.10, 1.9.2"]);
    assert_eq!(version_lines(&json!({"name": "x"})), None);
}

#[test]
fn a_rank_over_a_type_counts_what_it_does_not_show() {
    let one = |name: usize, points: Vec<(String, f64)>| Series { resource: format!("app-{name}"), metric: String::from("Cpu"), unit: String::from("Percent"), points, ..Series::default() };
    let mut series: Vec<Series> = (0..25_u32).map(|i| one(i as usize, vec![(String::from("2026-12-28T01:00"), f64::from(100 - i))])).collect();
    series.push(one(99, Vec::new()));
    let lines = ranks_of_type(&series, "Average", "microsoft.app/containerapps", 26);
    assert_eq!(lines[1], "Cpu: 25 with values, 1 without (switched off, not used or not measured)");
    assert!(lines[2].starts_with("1 app-0 | Cpu (Percent) | mean 100"), "{}", lines[2]);
    assert_eq!(lines.last().unwrap(), "the other 5 are all lower than number 20");
}

#[test]
fn a_machine_that_networks_need_stands_before_the_other_stops() {
    let row = |target: &str, now: &str| json!({"operation": "Microsoft.Compute/virtualMachines/deallocate/action", "target": target, "now": now});
    let off = still_off(&[row("rg/VM-Hub", STILL_OFF), row("rg/vm-test", STILL_OFF), row("rg/vm-back", "")]);
    assert_eq!(off, BTreeSet::from([String::from("vm-hub"), String::from("vm-test")]));
    let networks = [
        String::from("BROKEN NOW, way out: 0.0.0.0/0 goes to 10.0.0.4, behind it VM vm-hub (rg) is PowerState/deallocated | used by 12 networks: a"),
        String::from("way out: 0.0.0.0/0 goes to 10.0.0.9, behind it VM vm-other (rg) is PowerState/running | used by 1 networks: b"),
    ];
    let lines = needed_lines(&off, &networks);
    assert_eq!((lines.len(), &lines[1]), (2, &networks[0]));
    assert!(needed_lines(&BTreeSet::from([String::from("vm-test")]), &networks).is_empty());
}

#[test]
fn a_name_for_the_activity_log_must_mean_one_resource() {
    assert_eq!(the_one("a", vec![String::from("/s/a")]).expect("one"), "/s/a");
    assert!(the_one("a", Vec::new()).expect_err("none").contains("\"group\""));
    assert!(the_one("a", vec![String::from("/s/a"), String::from("/t/a")]).expect_err("two").contains("/s/a or /t/a"));
}

#[test]
fn a_sum_of_costs_names_its_days() {
    let now = 1_772_323_210; // 2026-03-01
    let head = |asked: &str| cost_period(asked, 30, now).1;
    assert!(head("last_month").starts_with("period 2026-02-01 to 2026-02-28: the calendar month before"));
    assert!(head("this_month").starts_with("period 2026-03-01 to 2026-03-01: this calendar month"));
    assert!(head("days").starts_with("period 2026-01-30 to 2026-03-01: the last 30 days"));
}

/// Azure that has values only for a long time back, as for a server that was stopped.
#[tokio::test]
async fn the_values_from_before_a_stop_are_read() {
    use fdai_http_runtime::axum::{self, extract::RawQuery, Json};
    let app = axum::Router::new().fallback(|RawQuery(query): RawQuery| async move {
        let query = query.unwrap_or_default();
        let from = query.split("timespan=").nth(1).and_then(|span| span.get(..10)).unwrap_or("").to_string();
        let long_ago = from < period(48).0[..10].to_string();
        let data = if long_ago && !query.contains("cpu_percent") { json!([{"timeStamp": "2026-12-01T01:00:00Z", "average": 41.5}, {"timeStamp": "2026-12-01T02:00:00Z"}]) } else { json!([]) };
        Json(json!({"value": [{"id": "", "name": {"value": "storage_percent"}, "unit": "Percent", "timeseries": [{"data": data}]}]}))
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    let reader = Reader { base: &base, token: "t", scope: &[] };
    let id = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.DBforPostgreSQL/flexibleServers/psql-a";
    let ask = |metric: &str, hours: i64| json!({"kind": "metrics", "resources": [id], "metrics": [metric], "hours": hours});
    let found = reader.metrics(&ask("storage_percent", 24)).await.expect("read");
    assert!(found.lines[0].starts_with("No value exists in the asked 24 hours") && found.lines[2].contains("41.5"), "{:?}", found.lines);
    assert_eq!(found.total, 1);
    let none = reader.metrics(&ask("cpu_percent", 24)).await.expect("read");
    assert!(none.lines[1].contains("no value in this period") && none.lines[2].contains("30 days hold no value"), "{:?}", none.lines);
    let direct = reader.metrics(&ask("storage_percent", 720)).await.expect("read");
    assert!(direct.lines[0].starts_with("period "));
}
