// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Why a Redis cache is slow: a busy processor, a full memory that drops keys, too many connections, or nothing in
//! the cache itself, and then the time is lost on the way to it or in the application.

use super::backends::{Part, not_read};
use super::*;

pub(super) const KINDS: [&str; 2] = ["/microsoft.cache/redis/", "/microsoft.cache/redisenterprise/"];
const BUSY: f64 = 80.0;
const FULL: f64 = 90.0;
/// An answer inside the cache takes less than this, in microseconds.
const QUICK: f64 = 1_000.0;
/// So many misses in a hundred are worth a word.
const MISSING: f64 = 50.0;
/// Metric, way to sum it up, and its name for a reader.
const LOAD: [(&str, &str, &str); 11] = [
    ("serverLoad", "maximum", "server load %"), ("percentProcessorTime", "maximum", "processor %"), ("usedmemorypercentage", "maximum", "memory %"),
    ("connectedclients", "maximum", "connections"), ("operationsPerSecond", "maximum", "commands in a second"), ("cacheLatency", "average", "time of an answer inside the cache in microseconds"),
    ("cacheRead", "maximum", "bytes read in a second"), ("cacheWrite", "maximum", "bytes written in a second"),
    ("evictedkeys", "total", "keys dropped because the memory was full"), ("cachehits", "total", "keys found"), ("cachemisses", "total", "keys not found"),
];

/// The values of one metric by time.
type Line = Vec<(String, f64)>;

fn top(line: &Line) -> Option<&(String, f64)> {
    line.iter().max_by(|a, b| a.1.total_cmp(&b.1))
}

fn total(line: &Line) -> f64 {
    line.iter().map(|point| point.1).sum()
}

fn highest(line: &Line) -> f64 {
    top(line).map_or(0.0, |point| point.1)
}

/// What the measured values say about the cause. `limit` is the number of connections that this size takes.
fn causes(of: &BTreeMap<&str, Line>, limit: Option<f64>) -> Vec<String> {
    let none = Line::new();
    let line = |name: &str| of.get(name).unwrap_or(&none);
    let at = |line: &Line| top(line).map(|point| in_korea(&point.0)).unwrap_or_default();
    let mut said = Vec::new();
    let (load, memory, clients, dropped, late) = (line("serverLoad"), line("usedmemorypercentage"), line("connectedclients"), line("evictedkeys"), line("cacheLatency"));
    let (load, name) = if highest(line("percentProcessorTime")) > highest(load) { (line("percentProcessorTime"), "processor") } else { (load, "server load") };
    if highest(load) >= BUSY {
        said.push(format!("THE CACHE IS BUSY: {name} reached {} % at {} (Korean time). Commands wait for one another then", round(highest(load)), at(load)));
    }
    if total(dropped) > 0.0 {
        said.push(format!("THE MEMORY IS FULL: keys were dropped to make room, most at {} (Korean time), with the memory at {} %", at(dropped), round(highest(memory))));
    } else if highest(memory) >= FULL {
        said.push(format!("THE MEMORY IS ALMOST FULL: {} % at {} (Korean time), no key was dropped yet", round(highest(memory)), at(memory)));
    }
    if let Some(limit) = limit.filter(|limit| *limit > 0.0 && highest(clients) >= limit * BUSY / 100.0) {
        said.push(format!("TOO MANY CONNECTIONS: {} of {limit} at {} (Korean time). New ones are refused at the limit", round(highest(clients)), at(clients)));
    }
    if let Some((moment, slowest)) = top(late) {
        let then = load.iter().find(|point| &point.0 == moment).map_or_else(String::new, |point| format!(", with the {name} at {} % then", round(point.1)));
        if *slowest >= QUICK {
            said.push(format!("SLOW ANSWERS INSIDE THE CACHE: {} microseconds at {} (Korean time){then}", round(*slowest), in_korea(moment)));
            if said.len() == 1 {
                said.push(String::from("nothing is at its limit, so single heavy commands (KEYS, large values, long scripts) are likely. Azure does not record which commands these are; the command SLOWLOG GET of the cache shows them"));
            }
        } else if said.is_empty() {
            said.push(format!("THE CACHE ITSELF IS QUICK: at most {} microseconds for an answer, and nothing is at its limit. A slow call loses its time before the cache: another region, the network, too few connections in the application, or large values", round(*slowest)));
        }
    }
    let (hits, misses) = (total(line("cachehits")), total(line("cachemisses")));
    if hits + misses > 0.0 && misses / (hits + misses) * 100.0 >= MISSING {
        said.push(format!("{} % of the looked-up keys were not there, so the application goes to its database for them", round(misses / (hits + misses) * 100.0)));
    }
    said
}

/// The size and the settings that matter for its speed.
fn about(own: &Value, databases: &[Value]) -> String {
    let (sku, settings) = (if own["sku"].is_object() { &own["sku"] } else { &own["properties"]["sku"] }, &own["properties"]["redisConfiguration"]);
    let text = |value: &Value| value.as_str().unwrap_or("?").to_string();
    let size = sku["family"].as_str().map_or_else(String::new, |family| format!(" {family}{}", sku["capacity"]));
    let mut said = vec![format!("size {}{size}", text(&sku["name"])), format!("state {}", text(own["properties"].get("resourceState").unwrap_or(&own["properties"]["provisioningState"])))];
    if let Some(policy) = settings["maxmemory-policy"].as_str() {
        said.push(format!("when the memory is full: {policy}"));
    }
    if let Some(shards) = own["properties"]["shardCount"].as_i64().filter(|n| *n > 1) {
        said.push(format!("{shards} shards"));
    }
    said.extend(databases.iter().map(|one| format!("database {}: {}, when the memory is full: {}", text(&one["name"]).rsplit('/').next().unwrap_or(""), text(&one["properties"]["clusteringPolicy"]), text(&one["properties"]["evictionPolicy"]))));
    said.join("; ")
}

impl Reader<'_> {
    pub(super) async fn cache(&self, id: &str, step: &str, span: (&str, &str)) -> Result<Found, String> {
        let is_managed = id.to_ascii_lowercase().contains(KINDS[1]);
        let (own, databases) = (format!("{id}?api-version={}", if is_managed { "2024-10-01" } else { "2024-03-01" }), format!("{id}/databases?api-version=2024-10-01"));
        let (own, databases, lines, errors) = tokio::join!(
            self.get(&own),
            async { if is_managed { self.pages(&databases).await } else { Ok(Vec::new()) } },
            futures_util::future::join_all(LOAD.iter().map(|(metric, kind, _)| self.split(id, metric, kind, step, span, ""))),
            async { if is_managed { Ok(Vec::new()) } else { self.split(id, "errors", "Maximum", step, span, "ErrorType eq '*'").await } },
        );
        let mut found = Found::default();
        let own = own.map_err(|why| found.notes.push(format!("its size was not read: {}", plain_error(&why, "").chars().take(160).collect::<String>()))).unwrap_or_default();
        if own.is_object() {
            found.lines.push(about(&own, databases.as_deref().unwrap_or_default()));
        }
        if let Some(Err(why)) = lines.iter().find(|_| lines.iter().all(Result::is_err)) {
            return Err(why.clone());
        }
        let mut missing = vec![("its databases", databases.as_ref().err()), ("its errors", errors.as_ref().err())];
        missing.extend(LOAD.iter().zip(&lines).map(|(metric, line)| (metric.2, line.as_ref().err())));
        found.notes.extend(not_read(&missing));
        let of: BTreeMap<&str, Line> = LOAD.iter().zip(&lines).filter_map(|(metric, parts)| Some((metric.0, parts.as_ref().ok()?.iter().flat_map(|part| part.points.clone()).collect()))).collect();
        let limit = &own["properties"]["redisConfiguration"]["maxclients"];
        found.lines.extend(causes(&of, limit.as_f64().or_else(|| limit.as_str()?.parse().ok())));
        found.lines.extend(LOAD.iter().zip(&lines).filter_map(|(metric, parts)| super::slow_queries::load_line(metric, parts.as_ref().ok()?)));
        found.lines.extend(errors.iter().flatten().filter(|part: &&Part| part.points.iter().any(|point| point.1 > 0.0)).map(|part| {
            let peak = part.points.iter().max_by(|a, b| a.1.total_cmp(&b.1)).cloned().unwrap_or_default();
            format!("errors of the kind {}: up to {} at {} (Korean time)", part.of.get("errortype").cloned().unwrap_or_default(), round(peak.1), in_korea(&peak.0))
        }));
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_part_is_named_and_a_metric_that_does_not_exist_is_not() {
        let (refused, unknown) = (String::from("HTTP 403"), String::from("Failed to find metric configuration for provider"));
        assert_eq!(not_read(&[("memory %", Some(&refused)), ("processor %", None), ("server load %", Some(&unknown)), ("its errors", Some(&refused))]).as_deref(), Some("NOT READ, so nothing is known about it: memory %, its errors (HTTP 403)"));
        assert_eq!(not_read(&[("server load %", Some(&unknown)), ("connections", None)]), None);
    }

    fn measured(values: &[(&'static str, &[f64])]) -> BTreeMap<&'static str, Line> {
        values.iter().map(|(name, points)| (*name, points.iter().enumerate().map(|(n, value)| (format!("2027-01-02T0{n}:00"), *value)).collect())).collect()
    }

    #[test]
    fn each_limit_is_named_with_its_value_and_time() {
        let said = causes(&measured(&[("serverLoad", &[20.0, 96.0]), ("usedmemorypercentage", &[80.0, 99.0]), ("evictedkeys", &[0.0, 40.0]), ("connectedclients", &[10.0, 900.0]), ("cacheLatency", &[200.0, 9_000.0])]), Some(1_000.0));
        assert_eq!(said.len(), 4, "{said:?}");
        assert!(said[0].contains("96 % at 01-02 10:00") && said[1].starts_with("THE MEMORY IS FULL") && said[2].contains("900 of 1000") && said[3].contains("with the server load at 96 % then"), "{said:?}");
        let managed = causes(&measured(&[("serverLoad", &[10.0]), ("percentProcessorTime", &[91.0])]), None);
        assert!(managed[0].contains("processor reached 91 %"), "{managed:?}");
    }

    #[test]
    fn a_quick_cache_sends_the_reader_elsewhere_and_a_slow_idle_one_to_its_commands() {
        let quick = causes(&measured(&[("serverLoad", &[5.0]), ("usedmemorypercentage", &[10.0]), ("cacheLatency", &[150.0])]), None);
        assert!(quick.len() == 1 && quick[0].starts_with("THE CACHE ITSELF IS QUICK"), "{quick:?}");
        let heavy = causes(&measured(&[("serverLoad", &[5.0]), ("cacheLatency", &[4_000.0]), ("cachehits", &[10.0]), ("cachemisses", &[90.0])]), None);
        assert!(heavy.len() == 3 && heavy[1].contains("SLOWLOG GET") && heavy[2].starts_with("90 %"), "{heavy:?}");
        assert!(causes(&BTreeMap::new(), None).is_empty());
    }
}
