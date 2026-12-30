// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Who did an act of the stored activity log. The store keeps no email of a person, so the name is read
//! from the activity log of Azure for the answer and is written nowhere.

use super::*;

const MAX_ACTS: usize = 60;
/// Up to this many targets are read one by one. More are read by the short moments of their acts.
const MAX_TARGETS: usize = 12;
const MAX_MOMENTS: usize = 16;
/// Acts of one deployment follow each other within this time.
const ONE_MOMENT_SECS: i64 = 120;
const DEADLINE: Duration = Duration::from_secs(6);
/// Azure keeps the activity log for 90 days.
const KEPT_SECS: i64 = 89 * 86_400;
const OBJECT_ID: &str = "http://schemas.microsoft.com/identity/claims/objectidentifier";

/// One stored act: the neutral id of its target, the operation, and the time to a part of a second.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, crate = "fdai_http_runtime::serde")]
pub(super) struct Act {
    target: String,
    operation: String,
    at: String,
}

/// The Azure id that a neutral id stands for, when its subscription is observed.
fn place_of<'a>(target: &str, scope: &'a [ReadScope]) -> Option<(&'a ReadScope, String)> {
    let (scope_ref, tail) = target.split_once('/')?;
    let hash = scope_ref.strip_prefix("scope-").filter(|hash| hash.len() == 16)?;
    let place = scope.iter().find(|s| fdai_contracts::digest::sha256_hex_raw(s.subscription.as_bytes()).starts_with(hash))?;
    // A role that was given for the whole subscription stands in no resource group.
    let id = match tail.strip_prefix("resource-group/") {
        Some(tail) => format!("/subscriptions/{}/resourcegroups/{tail}", place.subscription),
        None => format!("/{tail}"),
    };
    let id = id.to_ascii_lowercase();
    id.starts_with(&format!("/subscriptions/{}/", place.subscription.to_ascii_lowercase())).then_some((place, id))
}

/// The first and the last second of the acts that follow each other, those with the most acts first.
fn moments(mut times: Vec<i64>) -> Vec<(i64, i64, usize)> {
    times.sort_unstable();
    let mut found: Vec<(i64, i64, usize)> = Vec::new();
    for at in times {
        match found.last_mut().filter(|last| at - last.1 <= ONE_MOMENT_SECS) {
            Some(last) => (last.1, last.2) = (at, last.2 + 1),
            None => found.push((at, at, 1)),
        }
    }
    found.sort_by_key(|moment| std::cmp::Reverse(moment.2));
    found
}

fn seconds(at: &str) -> Option<i64> {
    fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(at)
}

/// Azure writes seven digits and leaves zeros out at the end.
fn same_instant(a: &str, b: &str) -> bool {
    let plain = |at: &str| at.trim_end_matches('Z').trim_end_matches('0').to_string();
    plain(a) == plain(b)
}

/// The person or the app of one act. Null when the log does not hold the act.
fn actor(events: &[Value], id: &str, act: &Act) -> Value {
    let event = events.iter().find(|event| {
        event["resourceId"].as_str().is_some_and(|own| own.eq_ignore_ascii_case(id))
            && event["operationName"]["value"].as_str().is_some_and(|own| own.eq_ignore_ascii_case(&act.operation))
            && event["eventTimestamp"].as_str().is_some_and(|own| same_instant(own, &act.at))
    });
    let Some(event) = event else { return Value::Null };
    let claim = |key: &str| event["claims"][key].as_str().unwrap_or("").trim();
    json!({"caller": event["caller"].as_str().unwrap_or(""), "name": claim("name"), "object_id": claim(OBJECT_ID)})
}

impl Reader<'_> {
    /// One entry for each act, in the same order.
    pub(super) async fn actors(&self, acts: &[Act]) -> Value {
        let now = fdai_contracts::digest::now_unix_secs_i64();
        let wanted: Vec<Option<(&ReadScope, String, i64)>> = acts
            .iter()
            .map(|act| {
                let at = seconds(&act.at).filter(|at| now - at < KEPT_SECS)?;
                place_of(&act.target, self.scope).map(|(place, id)| (place, id, at))
            })
            .collect();
        let targets: BTreeSet<&String> = wanted.iter().flatten().map(|(_, id, _)| id).collect();
        // What is read together: the filter, and the first and last second.
        let mut parts: Vec<(&ReadScope, String, i64, i64)> = Vec::new();
        if targets.len() <= MAX_TARGETS {
            for (place, id, at) in wanted.iter().flatten() {
                let filter = format!(" and resourceUri eq '{}'", id.replace('\'', "''"));
                match parts.iter_mut().find(|part| part.1 == filter) {
                    Some(part) => (part.2, part.3) = (part.2.min(*at), part.3.max(*at)),
                    None => parts.push((place, filter, *at, *at)),
                }
            }
        } else {
            // Whole groups over a day are thousands of events. The moments of the acts are few.
            let mut all: Vec<(&ReadScope, (i64, i64, usize))> = Vec::new();
            for place in self.scope {
                let times = wanted.iter().flatten().filter(|(own, ..)| own.subscription == place.subscription).map(|(.., at)| *at).collect();
                all.extend(moments(times).into_iter().map(|moment| (place, moment)));
            }
            all.sort_by_key(|(_, moment)| std::cmp::Reverse(moment.2));
            parts.extend(all.into_iter().take(MAX_MOMENTS).map(|(place, (from, to, _))| (place, String::new(), from, to)));
        }
        let reads = parts.iter().map(|(place, filter, from, to)| async move {
            let text = |at: i64| format_utc_rfc3339(at.max(0).unsigned_abs());
            let filter = format!("eventTimestamp ge '{}' and eventTimestamp le '{}'{filter}", text(from - 1), text(to + 2));
            let read = self.events_with(place, &filter, "caller,claims,operationName,eventTimestamp,resourceId,resourceGroupName");
            tokio::time::timeout(DEADLINE, read).await.unwrap_or_else(|_| Err(String::from("the activity log took too long")))
        });
        let (mut events, mut error) = (Vec::new(), None);
        for answer in futures_util::future::join_all(reads).await {
            match answer {
                Ok((read, _)) => events.extend(read),
                Err(why) => error = Some(why),
            }
        }
        let found: Vec<Value> = acts
            .iter()
            .zip(&wanted)
            .map(|(act, place)| place.as_ref().map_or(Value::Null, |(_, id, _)| actor(&events, id, act)))
            .collect();
        json!({"acts": found, "error": error})
    }
}

pub(super) fn too_many(acts: &[Act]) -> bool {
    acts.len() > MAX_ACTS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_act_gets_the_name_of_exactly_its_event() {
        let scope = [ReadScope { subscription: "00000000-0000-0000-0000-000000000001".into(), name: "a".into(), groups: Vec::new() }];
        let hash = fdai_contracts::digest::sha256_hex_raw(scope[0].subscription.as_bytes());
        let target = format!("scope-{}/resource-group/rg-a/providers/microsoft.app/containerapps/web", &hash[..16]);
        let (_, id) = place_of(&target, &scope).unwrap_or_else(|| panic!("no place"));
        assert_eq!(id, "/subscriptions/00000000-0000-0000-0000-000000000001/resourcegroups/rg-a/providers/microsoft.app/containerapps/web");
        let role = format!("scope-{}/subscriptions/{}/providers/microsoft.authorization/roleassignments/r", &hash[..16], scope[0].subscription);
        assert!(place_of(&role, &scope).is_some_and(|(_, id)| id.ends_with("01/providers/microsoft.authorization/roleassignments/r")));
        assert_eq!(moments(vec![1_000, 5, 100, 5_000, 200]), [(5, 200, 3), (1_000, 1_000, 1), (5_000, 5_000, 1)]);
        assert!(place_of("scope-0000000000000000/resource-group/rg-a", &scope).is_none(), "a subscription that is not observed is never read");
        let event = |at: &str, name: &str| json!({"resourceId": id.to_uppercase(), "operationName": {"value": "Microsoft.App/containerApps/stop/action"},
            "eventTimestamp": at, "caller": format!("{name}@example.com"), "claims": {"name": name, OBJECT_ID: "o-1"}});
        let events = [event("2026-12-28T01:00:00.12Z", "ann"), event("2026-12-28T01:00:00.13Z", "bob")];
        let act = |at: &str, operation: &str| Act { target: target.clone(), operation: operation.into(), at: at.into() };
        let stop = "microsoft.app/containerapps/stop/action";
        assert_eq!(actor(&events, &id, &act("2026-12-28T01:00:00.1300000Z", stop)), json!({"caller": "bob@example.com", "name": "bob", "object_id": "o-1"}));
        assert_eq!(actor(&events, &id, &act("2026-12-28T01:00:01Z", stop)), Value::Null);
        assert_eq!(actor(&events, &id, &act("2026-12-28T01:00:00.12Z", "microsoft.app/containerapps/start/action")), Value::Null);
    }
}
