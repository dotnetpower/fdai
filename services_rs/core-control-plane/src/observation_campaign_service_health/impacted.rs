// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The resources that Azure names for an active Service Health event.
//!
//! Azure Resource Graph answers for all subscriptions in one call. What Azure does not name stays
//! unknown: an answer that is missing or cut never reads as "no resource".

use super::{bounded, scope_for, EventStatus, ServiceHealthRead, MAX_LABEL_CHARS};
use crate::azure_inventory_observer::to_neutral_id;
use crate::observation_campaign_collectors::arm_request_json;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Resources that one alert keeps. The count is always the full one.
pub(super) const MAX_RESOURCES: usize = 50;
const MAX_EVENTS: usize = 200;
const MAX_ROWS: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ImpactedResource {
    /// Azure reports its part of the event as over. `false` sorts first.
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub start: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub end: Option<String>,
    /// The ID that the inventory uses for the same resource.
    #[serde(rename = "ref")]
    pub resource_ref: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImpactedList {
    pub total: usize,
    /// In resource groups that this installation was told not to watch.
    pub outside: usize,
    pub items: Vec<ImpactedResource>,
}

/// Lists by scope and tracking ID. An event outside `asked`, or any event while `complete` is
/// `false`, has an unknown list.
#[derive(Clone, Debug, Default)]
pub struct ImpactedRead {
    pub complete: bool,
    pub asked: BTreeSet<String>,
    pub lists: BTreeMap<(String, String), ImpactedList>,
}

fn query(events: &BTreeSet<String>, allowed: &BTreeMap<String, Vec<String>>, subs: &[&str]) -> String {
    let quoted = |values: &mut dyn Iterator<Item = String>| {
        values.map(|v| format!("'{}'", v.replace(['\'', '\\'], ""))).collect::<Vec<_>>().join(", ")
    };
    let limited: Vec<(&str, &Vec<String>)> = subs
        .iter()
        .filter_map(|sub| {
            allowed.get(&sub.to_ascii_lowercase()).filter(|groups| !groups.is_empty()).map(|groups| (*sub, groups))
        })
        .collect();
    let inside = if limited.is_empty() {
        String::from("true")
    } else {
        format!(
            "not(subscriptionId in~ ({})) or strcat(subscriptionId, '/', tostring(properties.resourceGroup)) in~ ({})",
            quoted(&mut limited.iter().map(|(sub, _)| (*sub).to_string())),
            quoted(&mut limited.iter().flat_map(|(sub, groups)| groups.iter().map(move |g| format!("{sub}/{g}")))),
        )
    };
    format!(
        "servicehealthresources \
         | where type =~ 'microsoft.resourcehealth/events/impactedresources' \
         | extend tid = tostring(split(id, '/')[6]) \
         | where tid in~ ({}) \
         | extend state = tostring(properties.status) \
         | extend done = state startswith 'Complete' or state startswith 'Finished' \
         | extend inside = {inside} \
         | order by done asc \
         | summarize total = countif(inside), outside = countif(not(inside)), \
             items = make_list_if(pack('id', properties.targetResourceId, 'type', properties.targetResourceType, \
               'done', done, 'start', properties.maintenanceStartTime, 'end', properties.maintenanceEndTime), \
               inside, {MAX_RESOURCES}) by subscriptionId, tid",
        quoted(&mut events.iter().cloned()),
    )
}

/// Azure writes a flexible database server as `…/servers/<name>` and says its real type beside it. The
/// inventory knows it by the real type.
fn resource_ref(id: &str, kind: &str) -> String {
    let neutral = to_neutral_id(id);
    let kind = kind.trim().trim_matches('/').to_ascii_lowercase();
    let Some((head, tail)) = neutral.split_once("/providers/") else {
        return neutral;
    };
    let given: Vec<&str> = tail.split('/').collect();
    let real: Vec<&str> = kind.split('/').collect();
    let ([namespace, _, name], [real_namespace, real_type]) = (given.as_slice(), real.as_slice()) else {
        return neutral;
    };
    if namespace != real_namespace || real_type.is_empty() {
        return neutral;
    }
    format!("{head}/providers/{namespace}/{real_type}/{name}")
}

fn parse(answer: &Value, asked: BTreeSet<String>) -> ImpactedRead {
    let count = |row: &Value, key: &str| row[key].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
    let time = |item: &Value, key: &str| {
        item[key].as_str().filter(|at| at.len() >= 19 && !at.starts_with("0001")).map(|at| bounded(at, MAX_LABEL_CHARS))
    };
    let Some(rows) = answer["data"].as_array() else {
        return ImpactedRead::default();
    };
    let cut = answer.get("$skipToken").and_then(Value::as_str).is_some_and(|token| !token.is_empty())
        || answer["resultTruncated"].as_bool() == Some(true)
        || answer["resultTruncated"].as_str().is_some_and(|cut| cut.eq_ignore_ascii_case("true"));
    let mut lists: BTreeMap<(String, String), ImpactedList> = BTreeMap::new();
    for row in rows {
        let (Some(subscription), Some(id)) = (row["subscriptionId"].as_str(), row["tid"].as_str()) else {
            continue;
        };
        let Some(id) = asked.iter().find(|known| known.eq_ignore_ascii_case(id)) else { continue };
        let list = lists.entry((subscription.to_ascii_lowercase(), id.clone())).or_default();
        list.total += count(row, "total");
        list.outside += count(row, "outside");
        list.items.extend(row["items"].as_array().into_iter().flatten().filter_map(|item| {
            Some(ImpactedResource {
                done: item["done"].as_bool().unwrap_or(false),
                start: time(item, "start"),
                end: time(item, "end"),
                resource_ref: resource_ref(item["id"].as_str()?, item["type"].as_str().unwrap_or_default()),
            })
        }));
    }
    ImpactedRead { complete: !cut, asked, lists }
}

/// Reads the affected resources of every active event in `reads` with one call. `allowed` holds the
/// resource groups of a subscription that is watched in part, by lower-case subscription ID.
pub async fn read_impacted_resources(
    reads: &[ServiceHealthRead],
    allowed: &BTreeMap<String, Vec<String>>,
    token: Option<&str>,
) -> ImpactedRead {
    let events: BTreeSet<String> = reads
        .iter()
        .flat_map(|read| &read.events)
        .filter(|event| event.status == EventStatus::Active)
        .map(|event| event.tracking_id.clone())
        // Azure's own IDs look like this. Nothing else enters the query.
        .filter(|id| id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        .take(MAX_EVENTS)
        .collect();
    let subs: Vec<&str> = reads.iter().map(|read| read.subscription_id.as_str()).collect();
    let (Some(token), false, false) = (token, events.is_empty(), subs.is_empty()) else {
        return ImpactedRead::default();
    };
    let body = json!({
        "subscriptions": subs,
        "query": query(&events, allowed, &subs),
        "options": { "resultFormat": "objectArray", "$top": MAX_ROWS }
    })
    .to_string();
    let url = "https://management.azure.com/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01";
    match arm_request_json(Method::POST, url, token, Some(body)).await {
        Ok(answer) => {
            let mut read = parse(&answer, events);
            // Azure answers with the subscription ID; everything stored uses the scope.
            read.lists = std::mem::take(&mut read.lists)
                .into_iter()
                .map(|((subscription, id), list)| {
                    let known = subs.iter().find(|sub| sub.eq_ignore_ascii_case(&subscription));
                    ((scope_for(known.copied().unwrap_or(&subscription)), id), list)
                })
                .collect();
            read
        }
        Err(error) => {
            eprintln!("[observation-campaign] source=service-health impacted resources not read: {error}");
            ImpactedRead::default()
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_keeps_the_real_type_and_a_cut_answer_is_not_complete() {
        let answer = json!({"data": [{
            "subscriptionId": "SUB-A", "tid": "abc-1", "total": 3, "outside": 1,
            "items": [{
                "id": "/subscriptions/sub-a/resourceGroups/RG-Example/providers/Microsoft.DBforPostgreSQL/servers/psql-example",
                "type": "Microsoft.DBforPostgreSQL/flexibleServers",
                "done": false, "start": "2027-01-02T07:05:00Z", "end": "0001-01-01T00:00:00Z"
            }]
        }], "resultTruncated": "false"});
        let read = parse(&answer, BTreeSet::from([String::from("ABC-1")]));
        assert!(read.complete);
        let list = &read.lists[&(String::from("sub-a"), String::from("ABC-1"))];
        assert_eq!((list.total, list.outside), (3, 1));
        assert!(list.items[0].resource_ref.ends_with(
            "/resource-group/rg-example/providers/microsoft.dbforpostgresql/flexibleservers/psql-example"
        ), "{}", list.items[0].resource_ref);
        assert_eq!(list.items[0].start.as_deref(), Some("2027-01-02T07:05:00Z"));
        assert_eq!(list.items[0].end, None, "Azure writes year 1 for a time that it does not know");
        let mut cut = answer.clone();
        cut["$skipToken"] = json!("next");
        assert!(!parse(&cut, BTreeSet::new()).complete);
        assert!(!parse(&json!({"error": 1}), BTreeSet::new()).complete);
    }

    #[test]
    fn a_type_that_does_not_fit_changes_nothing() {
        let id = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-1";
        assert_eq!(resource_ref(id, "Microsoft.Web/sites"), to_neutral_id(id));
        assert_eq!(resource_ref(id, ""), to_neutral_id(id));
        assert_eq!(resource_ref(id, "Microsoft.Compute/virtualMachines"), to_neutral_id(id));
    }

    #[test]
    fn a_subscription_that_is_watched_in_part_counts_other_groups_apart() {
        let events = BTreeSet::from([String::from("ABC-1")]);
        let allowed = BTreeMap::from([(String::from("sub-a"), vec![String::from("rg-one")])]);
        let text = query(&events, &allowed, &["SUB-A", "sub-b"]);
        assert!(text.contains("not(subscriptionId in~ ('SUB-A')) or") && text.contains("in~ ('SUB-A/rg-one')"), "{text}");
        assert!(query(&events, &BTreeMap::new(), &["sub-b"]).contains("inside = true"));
    }
}
