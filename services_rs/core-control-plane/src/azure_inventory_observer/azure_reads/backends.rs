// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which servers behind an Application Gateway, a load balancer or Azure Front Door take no traffic, and why.
//!
//! The state over time comes from metrics, which a reader may see. The reason of an Application Gateway for
//! each server needs a role that could also change networks, so a person can only lend their own right for it.

use super::*;

/// One line of a metric that is split by its dimensions.
pub(super) struct Part {
    pub(super) of: BTreeMap<String, String>,
    pub(super) points: Vec<(String, f64)>,
}

fn parts_of(answer: &Value, kind: &str) -> Vec<Part> {
    let field = kind.to_ascii_lowercase();
    answer["value"][0]["timeseries"].as_array().into_iter().flatten().map(|line| {
        let named = line["metadatavalues"].as_array().into_iter().flatten();
        Part {
            of: named.filter_map(|one| Some((one["name"]["value"].as_str()?.to_ascii_lowercase(), one["value"].as_str()?.to_string()))).collect(),
            points: line["data"].as_array().into_iter().flatten().filter_map(|p| Some((p["timeStamp"].as_str()?.get(..16)?.to_string(), p[&field].as_f64()?))).collect(),
        }
    }).collect()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn rows(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// The last value, and since when it is at this side of `good`.
fn state_line(points: &[(String, f64)], good: f64) -> Option<(f64, String)> {
    let (_, last) = points.last()?;
    let is_bad = |value: f64| value < good;
    let turned = points.iter().rposition(|(_, value)| is_bad(*value) != is_bad(*last)).map(|at| &points[at + 1].0);
    let since = turned.map_or_else(|| String::from("for the whole period"), |at| format!("since {} (Korean time)", in_korea(at)));
    let worst = points.iter().min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, low)| !is_bad(*last) && is_bad(*low));
    Some((*last, worst.map_or_else(|| since.clone(), |(at, low)| format!("{since}, lowest {} at {}", round(*low), in_korea(at)))))
}

/// How a gateway is set up: what it listens to, where it sends it, and what it expects from a healthy server.
fn gateway_lines(own: &Value) -> Vec<String> {
    let at = |value: &Value| last_part(text(value, "id")).to_string();
    let mut lines = vec![format!("configuration: {} {}, {}", text(&own["sku"], "name"), text(own, "operationalState"), text(own, "provisioningState"))];
    for pool in rows(&own["backendAddressPools"]) {
        let p = &pool["properties"];
        let mut addresses: Vec<&str> = rows(&p["backendAddresses"]).map(|one| one["fqdn"].as_str().or_else(|| one["ipAddress"].as_str()).unwrap_or("")).collect();
        addresses.extend(rows(&p["backendIPConfigurations"]).map(|one| text(one, "id").split('/').nth(8).unwrap_or("")));
        lines.push(format!("pool {}: {}", text(pool, "name"), if addresses.is_empty() { String::from("NO SERVER IN IT") } else { addresses.join(", ") }));
    }
    for one in rows(&own["backendHttpSettingsCollection"]) {
        let p = &one["properties"];
        let host = if p["pickHostNameFromBackendAddress"] == true { "the name of the server" } else { p["hostName"].as_str().filter(|h| !h.is_empty()).unwrap_or("the name that the visitor asked for") };
        lines.push(format!("settings {}: {} port {}, host name sent: {host}, time limit {} s, probe {}", text(one, "name"), text(p, "protocol"), p["port"], p["requestTimeout"], if p["probe"].is_object() { at(&p["probe"]) } else { String::from("default") }));
    }
    for one in rows(&own["probes"]) {
        let p = &one["properties"];
        let codes: Vec<&str> = strings(&p["match"], "statusCodes");
        lines.push(format!("probe {}: {} {}{} every {} s, time limit {} s, off after {} failures, healthy on {}", text(one, "name"), text(p, "protocol"), text(p, "host"), text(p, "path"), p["interval"], p["timeout"], p["unhealthyThreshold"], if codes.is_empty() { String::from("200-399") } else { codes.join(" ") }));
    }
    for one in rows(&own["requestRoutingRules"]) {
        let p = &one["properties"];
        lines.push(format!("rule {}: listener {} to pool {} with settings {}", text(one, "name"), at(&p["httpListener"]), at(&p["backendAddressPool"]), at(&p["backendHttpSettings"])));
    }
    lines
}

/// What the gateway itself says about each server, the failing ones first.
fn server_lines(answer: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    for pool in rows(&answer["backendAddressPools"]) {
        let name = last_part(text(&pool["backendAddressPool"], "id"));
        for settings in rows(&pool["backendHttpSettingsCollection"]) {
            let used = last_part(text(&settings["backendHttpSettings"], "id"));
            for server in rows(&settings["servers"]) {
                let health = text(server, "health");
                let why = fdai_domain_core::telemetry_governance::redact_untrusted_log_payload(text(server, "healthProbeLog")).sanitized;
                let is_up = health.eq_ignore_ascii_case("up") || health.eq_ignore_ascii_case("healthy");
                lines.push((is_up, format!("server {} in pool {name} with settings {used}: {}{}", text(server, "address"), if is_up { "HEALTHY" } else { "UNHEALTHY" }, if why.is_empty() { format!(" ({health})") } else { format!(". Azure says: {}", why.chars().take(500).collect::<String>()) })));
            }
        }
    }
    lines.sort_by_key(|(is_up, _)| *is_up);
    lines.into_iter().map(|(_, line)| line).collect()
}

fn balancer_lines(own: &Value) -> Vec<String> {
    let probe_of = |rule: &Value| last_part(text(&rule["properties"]["probe"], "id")).to_string();
    let mut lines: Vec<String> = rows(&own["probes"]).map(|one| {
        let p = &one["properties"];
        format!("probe {}: {} port {}{}, every {} s", text(one, "name"), text(p, "protocol"), p["port"], p["requestPath"].as_str().map(|path| format!(" {path}")).unwrap_or_default(), p["intervalInSeconds"])
    }).collect();
    lines.extend(rows(&own["loadBalancingRules"]).map(|one| {
        let p = &one["properties"];
        format!("rule {}: {} port {} to port {}, probe {}", text(one, "name"), text(p, "protocol"), p["frontendPort"], p["backendPort"], if probe_of(one).is_empty() { String::from("none") } else { probe_of(one) })
    }));
    lines
}

/// Which parts of an answer are missing because Azure refused or did not answer, so that silence is not taken for
/// "nothing happened". A metric that this kind or size does not have is no gap.
pub(super) fn not_read(parts: &[(&str, Option<&String>)]) -> Option<String> {
    let missing: Vec<(&str, &String)> = parts.iter().filter_map(|(what, why)| Some((*what, (*why)?))).filter(|(_, why)| !why.contains("Failed to find metric")).collect();
    let (_, first) = missing.first()?;
    Some(format!("NOT READ, so nothing is known about it: {} ({})", missing.iter().map(|one| one.0).collect::<Vec<_>>().join(", "), plain_error(first, "").chars().take(160).collect::<String>()))
}

impl Reader<'_> {
    /// The one resource of these types that a name means.
    pub(super) async fn one_target(&self, read: &Value, kinds: &[&str], they: &str) -> Result<String, String> {
        let target = read["target"].as_str().unwrap_or("");
        let ids = self.real_ids(&[target]).await;
        let fitting: Vec<&String> = ids.iter().filter(|id| kinds.iter().any(|kind| id.to_ascii_lowercase().contains(kind))).collect();
        match fitting.as_slice() {
            [one] => {
                checked_read(&json!({"kind": "diagnose", "target": one}), self.scope)?;
                Ok((*one).clone())
            }
            [] => Err(format!("{target} was not found, or it is none of these: {they}")),
            many => Err(format!("several resources have this name, so give the full id of one: {}", many.iter().take(5).map(|id| id.as_str()).collect::<Vec<_>>().join(" and "))),
        }
    }

    /// A metric split by its dimensions, which `filter` names. Without a number Azure gives only ten of them.
    pub(super) async fn split(&self, id: &str, metric: &str, kind: &str, step: &str, (from, to): (&str, &str), filter: &str) -> Result<Vec<Part>, String> {
        let filter = if filter.is_empty() { String::new() } else { format!("&$filter={}&top=200", in_url(filter)) };
        let path = format!("{id}/providers/Microsoft.Insights/metrics?api-version=2023-10-01&metricnames={}&aggregation={kind}&interval={step}&timespan={}/{}{filter}", in_url(metric), in_url(from), in_url(to));
        let answer = self.get(&path).await?;
        // A metric that failed comes with status 200 and no series, which would read as nothing counted.
        match answer["value"][0]["errorCode"].as_str() {
            Some(code) if !code.eq_ignore_ascii_case("success") => Err(format!("Azure did not give the metric {metric} ({code})")),
            _ => Ok(parts_of(&answer, kind)),
        }
    }

    pub(super) async fn backends(&self, read: &Value) -> Result<Found, String> {
        let id = self.one_target(read, &["/applicationgateways/", "/loadbalancers/", "/microsoft.cdn/profiles/"], "an Application Gateway, a load balancer, an Azure Front Door profile").await?;
        let hours = read["hours"].as_i64().unwrap_or(3);
        let (from, to) = period(hours);
        let span = (from.as_str(), to.as_str());
        let low = id.to_ascii_lowercase();
        let mut found = if low.contains("/applicationgateways/") {
            self.gateway(&id, span).await?
        } else if low.contains("/loadbalancers/") {
            self.balancer(&id, span).await?
        } else {
            self.front_door(&id, span).await?
        };
        found.lines.insert(0, format!("{} over the last {hours} hours", last_part(&id)));
        found.total = found.lines.len();
        Ok(found)
    }

    async fn gateway(&self, id: &str, span: (&str, &str)) -> Result<Found, String> {
        let by_pool = "BackendSettingsPool eq '*'";
        let (own, health) = ([id.to_string()], format!("{id}/backendhealth"));
        let (own, bad, good, codes, answer) = tokio::join!(
            self.rows_by_id(&own, "properties"),
            self.split(id, "UnhealthyHostCount", "Average", "PT5M", span, by_pool),
            self.split(id, "HealthyHostCount", "Average", "PT5M", span, by_pool),
            self.split(id, "BackendResponseStatus", "Total", "PT1H", span, "HttpStatusGroup eq '*'"),
            tokio::time::timeout(Duration::from_secs(17), self.ask_later(&health, None))
        );
        let (own, mut found) = (own?, Found::default());
        let Some(own) = own.first() else { return Err(String::from("the configuration of this gateway was not found")) };
        match answer {
            Ok(Ok(answer)) => found.lines.extend(server_lines(&answer)),
            _ if text(&own["properties"], "operationalState") != "Running" => found.notes.push(String::from("the gateway itself is not running, so it checks no server and answers no visitor")),
            Ok(Err(why)) if why.contains("AuthorizationFailed") => found.notes.push(String::from("the reason for each server needs the role Network Contributor, which FDAI does not hold because it could also change networks")),
            Ok(Err(why)) => found.notes.push(format!("the reason for each server was not read: {}", plain_error(&why, "").chars().take(200).collect::<String>())),
            Err(_) => found.notes.push(String::from("the gateway did not tell the reason for each server in time")),
        }
        match (bad, good) {
            (Ok(bad), Ok(good)) => {
                let pool = |part: &Part| part.of.get("backendsettingspool").cloned().unwrap_or_default();
                for part in &bad {
                    // Written the other way round, a count of zero is the good side.
                    let turned: Vec<(String, f64)> = part.points.iter().map(|(at, n)| (at.clone(), -n)).collect();
                    let Some((_, since)) = state_line(&turned, 0.0) else { continue };
                    let now = part.points.last().map_or(0.0, |p| p.1);
                    let healthy = good.iter().find(|one| pool(one) == pool(part)).and_then(|one| one.points.last()).map_or_else(|| String::from("?"), |p| round(p.1).to_string());
                    let since = since.split(", lowest").next().unwrap_or("").to_string();
                    found.lines.push(format!("{}: {} healthy, {} unhealthy addresses (a server name can have several), {since}", pool(part).replace('~', " with "), healthy, round(now)));
                }
                if bad.is_empty() {
                    found.notes.push(String::from("no count of healthy servers in this period, so the gateway was stopped or had no traffic"));
                }
            }
            (Err(why), _) | (_, Err(why)) => found.notes.push(format!("the number of healthy servers was not read: {why}")),
        }
        let codes: Vec<String> = codes.unwrap_or_default().iter().map(|part| format!("{} {}", part.of.values().next().map_or("", String::as_str), round(part.points.iter().map(|p| p.1).sum()))).collect();
        if !codes.is_empty() {
            found.lines.push(format!("answers of the servers: {}", codes.join(", ")));
        }
        found.lines.extend(gateway_lines(&own["properties"]));
        Ok(found)
    }

    async fn balancer(&self, id: &str, span: (&str, &str)) -> Result<Found, String> {
        let own = [id.to_string()];
        let (own, probed, front) = tokio::join!(
            self.rows_by_id(&own, "properties, sku = tostring(sku.name)"),
            self.split(id, "DipAvailability", "Average", "PT5M", span, "BackendIPAddress eq '*' and BackendPort eq '*'"),
            self.split(id, "VipAvailability", "Average", "PT5M", span, "")
        );
        let (own, mut found) = (own?, Found::default());
        let Some(own) = own.first() else { return Err(String::from("the configuration of this load balancer was not found")) };
        let parts = match probed {
            Ok(parts) => parts,
            Err(why) => {
                found.notes.push(format!("the probe results were not read: {why}"));
                Vec::new()
            }
        };
        let ip = |part: &Part| part.of.get("backendipaddress").cloned().unwrap_or_default();
        // The same address can exist in another network, so only the interfaces of this balancer count.
        let cards: Vec<String> = rows(&own["properties"]["backendAddressPools"]).flat_map(|pool| rows(&pool["properties"]["backendIPConfigurations"])).map(|one| low_id(text(one, "id"))).collect();
        let cards: Vec<String> = cards.iter().filter_map(|id| id.split("/ipconfigurations").next().map(String::from)).collect();
        let known = self.rows_by_id(&cards, "machine = tolower(tostring(properties.virtualMachine.id)), ips = tostring(properties.ipConfigurations)").await.unwrap_or_default();
        let machines: Vec<String> = known.iter().map(|row| text(row, "machine").to_string()).filter(|id| !id.is_empty()).collect();
        let states = self.rows_by_id(&machines, "id = tolower(id), name, power = tostring(properties.extended.instanceView.powerState.code)").await.unwrap_or_default();
        let name = |ip: &str| {
            let card = known.iter().find(|row| text(row, "ips").contains(&format!("\"{ip}\"")))?;
            let state = states.iter().find(|row| row["id"] == card["machine"])?;
            Some(format!(" (VM {}, {})", text(state, "name"), text(state, "power")))
        };
        let mut servers: Vec<(bool, String)> = parts.iter().filter_map(|part| {
            let (now, since) = state_line(&part.points, 99.5)?;
            let at = ip(part);
            Some((now >= 99.5, format!("server {at}{} {}: {}, {} % of the probes answered now, {since}", name(&at).unwrap_or_default(), part.of.get("backendport").filter(|port| *port != "0").map_or_else(|| String::from("on all ports"), |port| format!("port {port}")), if now >= 99.5 { "HEALTHY" } else { "UNHEALTHY" }, round(now))))
        }).collect();
        servers.sort();
        let is_down = servers.iter().any(|(is_up, _)| !is_up);
        found.lines.extend(servers.into_iter().map(|(_, line)| line));
        if is_down {
            found.lines.push(String::from("a probe comes from 168.63.129.16 (tag AzureLoadBalancer): the NSG and the firewall inside the server must allow it, and the application must listen on the port of the probe"));
        }
        if parts.is_empty() {
            let basic = text(own, "sku").eq_ignore_ascii_case("basic");
            found.notes.push(String::from(if basic { "a Basic load balancer measures no probes" } else { "no probe result in this period: no server is behind it, or all of them are switched off" }));
        }
        if let Some((now, since)) = front.unwrap_or_default().first().and_then(|part| state_line(&part.points, 99.5)) {
            found.lines.push(format!("the front side is available to {} %, {since}", round(now)));
        }
        found.lines.extend(balancer_lines(&own["properties"]));
        Ok(found)
    }

    async fn front_door(&self, id: &str, span: (&str, &str)) -> Result<Found, String> {
        let groups = format!("{id}/originGroups?api-version=2024-02-01");
        let (health, codes, groups) = tokio::join!(
            self.split(id, "OriginHealthPercentage", "Average", "PT5M", span, "Origin eq '*' and OriginGroup eq '*'"),
            self.split(id, "RequestCount", "Total", "PT1H", span, "HttpStatusGroup eq '*'"),
            self.pages(&groups)
        );
        let (health, mut found) = (health?, Found::default());
        let of = |part: &Part, key: &str| part.of.get(key).cloned().unwrap_or_default();
        let mut origins: Vec<(bool, String)> = health.iter().filter_map(|part| {
            let (now, since) = state_line(&part.points, 99.5)?;
            Some((now >= 99.5, format!("origin {} in group {}: {}, {} % of the probes answered now, {since}", of(part, "origin"), of(part, "origingroup"), if now >= 99.5 { "HEALTHY" } else { "UNHEALTHY" }, round(now))))
        }).collect();
        origins.sort();
        found.lines.extend(origins.into_iter().map(|(_, line)| line));
        if health.is_empty() {
            found.notes.push(String::from("no probe result in this period. Front Door does not probe a group that has only one origin or no probe"));
        }
        let codes: Vec<String> = codes.unwrap_or_default().iter().map(|part| format!("{} {}", of(part, "httpstatusgroup"), round(part.points.iter().map(|p| p.1).sum()))).collect();
        if !codes.is_empty() {
            found.lines.push(format!("answers to visitors: {}", codes.join(", ")));
        }
        for one in groups.unwrap_or_default() {
            let p = &one["properties"]["healthProbeSettings"];
            let probe = if p.is_object() { format!("{} {} {} every {} s", text(p, "probeProtocol"), text(p, "probeRequestType"), text(p, "probePath"), p["probeIntervalInSeconds"]) } else { String::from("none") };
            found.lines.push(format!("group {}: probe {probe}", text(&one, "name")));
        }
        Ok(found)
    }
}

fn low_id(id: &str) -> String {
    id.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(points: &[(&str, f64)]) -> Vec<(String, f64)> {
        points.iter().map(|(at, value)| (format!("2026-12-28T{at}"), *value)).collect()
    }

    #[test]
    fn a_failing_server_says_since_when() {
        let (now, since) = state_line(&at(&[("01:00", 100.0), ("01:05", 100.0), ("01:10", 0.0), ("01:15", 0.0)]), 99.5).unwrap();
        assert_eq!((now, since.as_str()), (0.0, "since 12-28 10:10 (Korean time)"));
        let (_, since) = state_line(&at(&[("01:00", 50.0), ("01:05", 100.0)]), 99.5).unwrap();
        assert_eq!(since, "since 12-28 10:05 (Korean time), lowest 50 at 12-28 10:00");
        assert_eq!(state_line(&at(&[("01:00", 100.0)]), 99.5).unwrap().1, "for the whole period");
        assert!(state_line(&[], 99.5).is_none(), "no value is no state");
    }

    #[test]
    fn the_failing_server_of_a_gateway_comes_first_with_its_reason() {
        let server = |address: &str, health: &str, why: &str| json!({"address": address, "health": health, "healthProbeLog": why});
        let answer = json!({"backendAddressPools": [{"backendAddressPool": {"id": "/x/backendAddressPools/web"}, "backendHttpSettingsCollection": [
            {"backendHttpSettings": {"id": "/x/backendHttpSettingsCollection/https"}, "servers": [server("10.0.0.4", "Healthy", "Success. Received 200 status code"), server("10.0.0.5", "Unhealthy", "Received invalid status code: 503")]}]}]});
        let lines = server_lines(&answer);
        assert_eq!(lines[0], "server 10.0.0.5 in pool web with settings https: UNHEALTHY. Azure says: Received invalid status code: 503");
        assert!(lines[1].contains("10.0.0.4") && lines[1].contains(": HEALTHY"));
    }

    #[test]
    fn a_gateway_tells_an_empty_pool_and_what_its_probe_expects() {
        let lines = gateway_lines(&json!({"sku": {"name": "Standard_v2"}, "operationalState": "Running",
            "backendAddressPools": [{"name": "empty", "properties": {}}, {"name": "web", "properties": {"backendAddresses": [{"fqdn": "app.example.com"}]}}],
            "backendHttpSettingsCollection": [{"name": "https", "properties": {"protocol": "Https", "port": 443, "pickHostNameFromBackendAddress": false, "requestTimeout": 20, "probe": {"id": "/p/probes/live"}}}],
            "probes": [{"name": "live", "properties": {"protocol": "Https", "path": "/healthz", "interval": 30, "timeout": 30, "unhealthyThreshold": 3, "match": {"statusCodes": ["200"]}}}]})).join("\n");
        assert!(lines.contains("pool empty: NO SERVER IN IT") && lines.contains("pool web: app.example.com"), "{lines}");
        assert!(lines.contains("host name sent: the name that the visitor asked for, time limit 20 s, probe live") && lines.contains("/healthz every 30 s, time limit 30 s, off after 3 failures, healthy on 200"), "{lines}");
    }

    #[test]
    fn a_metric_is_split_by_its_dimensions() {
        let answer = json!({"value": [{"timeseries": [{"metadatavalues": [{"name": {"value": "BackendIPAddress"}, "value": "10.0.0.4"}],
            "data": [{"timeStamp": "2026-12-28T01:00:00Z"}, {"timeStamp": "2026-12-28T01:05:00Z", "average": 87.5}]}]}]});
        let parts = parts_of(&answer, "Average");
        assert_eq!((parts.len(), parts[0].of["backendipaddress"].as_str(), parts[0].points.len()), (1, "10.0.0.4", 1), "a time without a value is none");
    }
}
