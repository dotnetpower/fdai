// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The processes of a web app or function app on each of its instances: memory, threads and what the threads wait
//! for. Azure gives this to a reader, so nobody has to agree first.

use super::*;
use std::collections::BTreeMap;

const SITES_API: &str = "2023-12-01";
const MAX_INSTANCES: usize = 5;
const MAX_PROCESSES: usize = 6;

/// How many threads are in each state, with the reason of a wait.
fn threads_by_state(own: &Value) -> String {
    let mut by: BTreeMap<String, usize> = BTreeMap::new();
    for thread in own["threads"].as_array().into_iter().flatten() {
        let inner = if thread["properties"].is_object() { &thread["properties"] } else { thread };
        let words = [&inner["state"], &inner["wait_reason"]].iter().filter_map(|value| value.as_str()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
        *by.entry(if words.is_empty() { String::from("state not given") } else { words }).or_default() += 1;
    }
    let mut by: Vec<(String, usize)> = by.into_iter().collect();
    by.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    by.iter().take(6).map(|(state, count)| format!("{count} {state}")).collect::<Vec<_>>().join(", ")
}

/// One process in one line. Values that Azure left out are not written as zero.
fn process_line(own: &Value) -> String {
    let mb = |key: &str| own[key].as_f64().filter(|bytes| *bytes > 0.0).map(|bytes| format!("{:.0} MB", bytes / 1_048_576.0));
    let text = |key: &str| own[key].as_str().filter(|text| !text.is_empty()).map(String::from);
    let count = |key: &str| own[key].as_u64();
    let mut parts = vec![format!("process {} (id {})", text("name").unwrap_or_else(|| String::from("without a name")), own["identifier"].as_u64().or_else(|| own["id"].as_u64()).map_or_else(|| String::from("not given"), |id| id.to_string()))];
    parts.extend(mb("working_set").map(|size| format!("memory {size}")));
    parts.extend(mb("private_memory").map(|size| format!("of its own {size}")));
    parts.extend(mb("peak_working_set").map(|size| format!("peak {size}")));
    parts.extend(count("handle_count").filter(|n| *n > 0).map(|n| format!("{n} handles")));
    parts.extend(text("total_cpu_time").map(|time| format!("processor time since its start {time}")));
    parts.extend(text("start_time").map(|at| format!("started {at}")));
    let threads = own["threads"].as_array().map_or(0, Vec::len);
    let threads = count("thread_count").map_or(threads, |n| usize::try_from(n).unwrap_or(0).max(threads));
    if threads > 0 {
        parts.push(format!("{threads} threads: {}", threads_by_state(own)));
    }
    parts.join(" | ")
}

impl Reader<'_> {
    pub(super) async fn app_processes(&self, id: &str) -> Result<Found, String> {
        let instances = self.pages(&format!("{id}/instances?api-version={SITES_API}")).await?;
        if instances.is_empty() {
            return Ok(Found { lines: vec![String::from("the app has no running instance now")], total: 1, ..Found::default() });
        }
        let of_instance = |instance: &Value| {
            let name = last_part(instance["name"].as_str().unwrap_or("")).to_string();
            async move {
                let base = format!("{id}/instances/{name}/processes");
                let list = self.pages(&format!("{base}?api-version={SITES_API}")).await?;
                let ids: Vec<String> = list.iter().filter_map(|one| one["properties"]["identifier"].as_u64().or_else(|| one["properties"]["id"].as_u64()).map(|id| id.to_string()).or_else(|| one["name"].as_str().map(|name| last_part(name).to_string()))).take(MAX_PROCESSES).collect();
                let details = futures_util::future::join_all(ids.iter().map(|one| {
                    let url = format!("{base}/{one}?api-version={SITES_API}");
                    async move { self.get(&url).await }
                })).await;
                let mut own: Vec<Value> = details.into_iter().flatten().map(|one| one["properties"].clone()).filter(Value::is_object).collect();
                own.sort_by(|a, b| b["working_set"].as_u64().cmp(&a["working_set"].as_u64()));
                Ok::<_, String>((name, list.len(), own))
            }
        };
        let answers = futures_util::future::join_all(instances.iter().take(MAX_INSTANCES).map(of_instance)).await;
        let (mut lines, mut notes, mut refused) = (Vec::new(), Vec::new(), None);
        for answer in answers {
            match answer {
                Ok((name, all, own)) => {
                    let short: String = name.chars().take(8).collect();
                    lines.push(format!("== instance {short}: {all} processes"));
                    lines.extend(own.iter().map(process_line));
                }
                Err(why) => refused = Some(why),
            }
        }
        if refused.is_none() && !lines.iter().any(|line| line.starts_with("process ")) {
            notes.push(String::from("Azure lists no process of an app on Linux. Its memory and processor are in \"metrics\", and its requests and errors in \"logs\""));
        }
        if let (true, Some(why)) = (lines.is_empty(), refused.clone()) {
            return Err(why);
        }
        if refused.is_some() {
            notes.push(String::from("not every instance answered"));
        }
        if instances.len() > MAX_INSTANCES {
            notes.push(format!("only {MAX_INSTANCES} of {} instances were read", instances.len()));
        }
        notes.push(String::from("the methods that run and the objects in the memory are not part of this"));
        Ok(Found { total: lines.len(), lines, notes, ..Found::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_says_what_its_threads_wait_for() {
        let own = json!({"identifier": 42, "name": "w3wp", "working_set": 209_715_200_u64, "thread_count": 3, "threads": [
            {"properties": {"state": "Wait", "wait_reason": "UserRequest"}}, {"properties": {"state": "Wait", "wait_reason": "UserRequest"}}, {"state": "Running"}]});
        assert_eq!(process_line(&own), "process w3wp (id 42) | memory 200 MB | 3 threads: 2 Wait UserRequest, 1 Running");
        assert_eq!(process_line(&json!({"id": 1})), "process without a name (id 1)", "what is not given is no zero");
    }
}
