// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The connection of Azure to another site: whether each VPN tunnel stands and since when, why its negotiation fails,
//! and whether both paths of an ExpressRoute circuit answer. The shared key of a connection is never read.

use super::backends::{Part, not_read};
use super::free_query::rows_of;
use super::*;

pub(super) const KINDS: [&str; 3] = ["/microsoft.network/virtualnetworkgateways/", "/microsoft.network/connections/", "/microsoft.network/expressroutecircuits/"];
const MOST: usize = 20;
const MOST_EVENTS: usize = 20;
/// Azure measures the two paths of a circuit in percent. Below this one was away for a while.
const STEADY: f64 = 99.5;
const BUSY: f64 = 80.0;
const VERSION: &str = "2024-05-01";

/// A sentence for what the negotiation of a tunnel says when it fails. The words are those of the protocol.
const REASONS: [(&[&str], &str); 7] = [
    (&["AUTHENTICATION_FAILED", "AUTHENTICATION FAILED", "CREDENTIALS ARE UNACCEPTABLE", "VERIFY SIGNATURE"], "the shared key is not the same on both sides"),
    (&["NO_PROPOSAL_CHOSEN", "NO PROPOSAL CHOSEN", "POLICY MATCH ERROR", "NO POLICY CONFIGURED"], "the two sides allow no common encryption (IKE or IPsec policy)"),
    (&["TS_UNACCEPTABLE", "TRAFFIC SELECTOR"], "the address ranges (traffic selectors) differ between the two sides"),
    (&["DPD", "PEER IS DEAD", "DEAD PEER"], "the other side stopped answering (dead peer detection)"),
    (&["TIMED OUT", "TIMEOUT", "NO RESPONSE", "RETRANSMI"], "the other side does not answer: it is off, its address is wrong, or UDP 500 and 4500 are blocked"),
    (&["INVALID_KE_PAYLOAD"], "the key exchange group (Diffie-Hellman) differs between the two sides"),
    (&["POLICY WAS NOT FOUND"], "this gateway had no connection or no policy that fits the address of the other side"),
];

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn reason_of(message: &str) -> Option<&'static str> {
    let upper = message.to_ascii_uppercase();
    REASONS.iter().find(|(words, _)| words.iter().any(|word| upper.contains(word))).map(|(_, said)| *said)
}

/// Azure writes the time of a tunnel in the American way, `01/02/2027 06:10:11`, or as usual.
fn tunnel_time(at: &str) -> String {
    let parts: Vec<&str> = at.split(['/', ' ', ':']).collect();
    let pad = |part: &str| format!("{part:0>2}");
    match parts.as_slice() {
        [month, day, year, hour, minute, ..] if at.contains('/') && !at.contains('M') => in_korea(&format!("{year}-{}-{}T{}:{}", pad(month), pad(day), pad(hour), pad(minute))),
        _ => at.get(..16).map_or_else(|| at.to_string(), in_korea),
    }
}

/// One connection with the state of each of its tunnels. Only named fields are taken, so a key never comes along.
fn connection_line(one: &Value, sites: &BTreeMap<String, String>) -> String {
    let own = &one["properties"];
    let status = text(own, "connectionStatus");
    let mark = if matches!(status, "Connected" | "") { "" } else { "NOT CONNECTED: " };
    let peer = ["localNetworkGateway2", "virtualNetworkGateway2", "peer"].into_iter().find_map(|key| own[key]["id"].as_str()).unwrap_or("");
    let site = sites.get(&peer.to_ascii_lowercase()).map_or_else(String::new, |site| format!(" ({site})"));
    let tunnels: Vec<String> = own["tunnelConnectionStatus"].as_array().into_iter().flatten().map(|tunnel| {
        let since = text(tunnel, "lastConnectionEstablishedUtcTime");
        format!("tunnel {}: {}{}, {} bytes in, {} bytes out", text(tunnel, "tunnel"), text(tunnel, "connectionStatus"), if since.is_empty() { String::from(", never established") } else { format!(", last established {} (Korean time)", tunnel_time(since)) }, tunnel["ingressBytesTransferred"], tunnel["egressBytesTransferred"])
    }).collect();
    let policy = match own["ipsecPolicies"].as_array().and_then(|list| list.first()) {
        Some(one) => format!("own policy: IKE {} {} {}, IPsec {} {}, PFS {}", text(one, "ikeEncryption"), text(one, "ikeIntegrity"), text(one, "dhGroup"), text(one, "ipsecEncryption"), text(one, "ipsecIntegrity"), text(one, "pfsGroup")),
        None => String::from("usual policy of Azure"),
    };
    format!("{mark}connection {} to {}{site}: {}, type {} {}, {}, BGP {}{}{}", text(one, "name"), if peer.is_empty() { "?" } else { last_part(peer) }, if status.is_empty() { "state not known" } else { status }, text(own, "connectionType"), text(own, "connectionProtocol"), policy, if own["enableBgp"] == true { "on" } else { "off" },
        if own["provisioningState"] == "Succeeded" { String::new() } else { format!(", change {}", text(own, "provisioningState")) },
        if tunnels.is_empty() { String::new() } else { format!("; {}", tunnels.join("; ")) })
}

/// The same failures of a negotiation in one line for each peer, with what they mean.
fn failure_lines(rows: &[Value]) -> Vec<String> {
    let mut all: BTreeMap<(String, &str), (f64, String, String)> = BTreeMap::new();
    for row in rows {
        // A failure that is not in the table stands in the words of Azure. Other lines tell of usual work.
        let said = text(row, "Said").trim();
        let Some(reason) = reason_of(said).or_else(|| (row["Failed"] == true && !said.is_empty()).then_some(said)) else { continue };
        let (times, first, last) = (row["Times"].as_f64().unwrap_or(0.0), text(row, "Since").to_string(), text(row, "Until").to_string());
        let one = all.entry((text(row, "Peer").to_string(), reason)).or_insert_with(|| (0.0, first.clone(), last.clone()));
        one.0 += times;
        one.1 = one.1.clone().min(first);
        one.2 = one.2.clone().max(last);
    }
    let at = |time: &str| time.get(..16).map(in_korea).unwrap_or_default();
    let mut lines: Vec<_> = all.into_iter().collect();
    lines.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    lines.into_iter().take(8).map(|((peer, reason), (times, first, last))| format!("NEGOTIATION with {} failed: {reason} ({times} attempts from {} to {}, Korean time)", if peer.is_empty() { "the other side" } else { &peer }, at(&first), at(&last))).collect()
}

fn mean(part: &Part) -> f64 {
    part.points.iter().map(|point| point.1).sum::<f64>() / part.points.len().max(1) as f64
}

/// Whether one path of a circuit was away, and since when.
fn path_line(what: &str, part: &Part) -> String {
    let of = |key: &str| part.of.get(key).cloned().unwrap_or_default();
    let name = format!("{what} of {} ({})", of("peeringtype"), of("peer"));
    let value = mean(part);
    match part.points.iter().filter(|point| point.1 < STEADY).collect::<Vec<_>>().as_slice() {
        [] => format!("{name}: answered all the time"),
        away => format!("INTERRUPTED {name}: {} % of the time, away first at {} and last at {} (Korean time){}", round(value), in_korea(&away[0].0), in_korea(&away[away.len() - 1].0), if part.points.last().is_some_and(|point| point.1 < STEADY) { ", STILL AWAY" } else { "" }),
    }
}

impl Reader<'_> {
    pub(super) async fn link(&self, id: &str, step: &str, span: (&str, &str)) -> Result<Found, String> {
        if id.to_ascii_lowercase().contains(KINDS[2]) {
            return self.circuit(id, step, span).await;
        }
        let mut found = Found::default();
        let (mut connections, mut gateways) = (vec![id.to_string()], vec![id.to_string()]);
        if id.to_ascii_lowercase().contains(KINDS[1]) {
            let own = self.get(&format!("{id}?api-version={VERSION}")).await?;
            gateways = ["virtualNetworkGateway1", "virtualNetworkGateway2"].into_iter().filter_map(|key| own["properties"][key]["id"].as_str()).filter(|id| id.starts_with('/')).map(String::from).collect();
        } else {
            let low = id.to_ascii_lowercase().replace('\'', "");
            // fdai-ignore: fdai-ql/rust-sqli-format reason=a read-only Resource Graph query, and the inserted id was resolved from the inventory and holds no quote
            let rows = self.fixed(&format!("resources | where type =~ 'microsoft.network/connections' and (tolower(tostring(properties.virtualNetworkGateway1.id)) == '{low}' or tolower(tostring(properties.virtualNetworkGateway2.id)) == '{low}') | project id")).await?;
            connections = rows.iter().filter_map(|row| row["id"].as_str()).map(String::from).collect();
        }
        let read = futures_util::future::join_all(connections.iter().take(MOST).map(|id| { let path = format!("{id}?api-version={VERSION}"); async move { self.get(&path).await } })).await;
        let (mut known, mut peers) = (Vec::new(), Vec::new());
        for (id, one) in connections.iter().zip(read) {
            match one {
                Ok(one) => {
                    peers.extend(["localNetworkGateway2", "peer"].into_iter().filter_map(|key| one["properties"][key]["id"].as_str()).map(String::from));
                    known.push(one);
                }
                Err(why) => found.notes.push(format!("connection {} was not read: {}", last_part(id), plain_error(&why, "").chars().take(160).collect::<String>())),
            }
        }
        let sites = self.rows_by_id(&peers, "id = tolower(id), address = coalesce(tostring(properties.gatewayIpAddress), tostring(properties.fqdn)), ranges = tostring(properties.localNetworkAddressSpace.addressPrefixes)").await;
        found.notes.extend(not_read(&[("the addresses of the other sites", sites.as_ref().err())]));
        let sites: BTreeMap<String, String> = sites.iter().flatten()
            .filter(|row| !text(row, "address").is_empty()).map(|row| (text(row, "id").to_string(), format!("address {}, its networks {}", text(row, "address"), text(row, "ranges")))).collect();
        known.sort_by_key(|one| text(&one["properties"], "connectionStatus") == "Connected");
        found.lines.extend(known.iter().map(|one| connection_line(one, &sites)));
        if connections.is_empty() {
            found.notes.push(String::from("this gateway has no connection"));
        }
        if connections.len() > MOST {
            found.notes.push(format!("only {MOST} of {} connections were read", connections.len()));
        }
        let parts = futures_util::future::join_all(gateways.iter().map(|gateway| self.gateway_to_site(gateway, step, span))).await;
        for part in parts {
            found.lines.extend(part.lines);
            found.notes.extend(part.notes);
        }
        for circuit in peers.iter().filter(|peer| peer.to_ascii_lowercase().contains(KINDS[2])).take(4) {
            match self.circuit(circuit, step, span).await {
                Ok(part) => { found.lines.extend(part.lines); found.notes.extend(part.notes); }
                Err(why) => found.notes.push(format!("circuit {} was not read: {}", last_part(circuit), plain_error(&why, "").chars().take(160).collect::<String>())),
            }
        }
        Ok(found)
    }

    /// The gateway itself: its size, what its tunnels carried and lost, and what it wrote about them.
    async fn gateway_to_site(&self, id: &str, step: &str, span: (&str, &str)) -> Found {
        let mut found = Found::default();
        let each = "ConnectionName eq '*' and RemoteIP eq '*'";
        let own = format!("{id}?api-version={VERSION}");
        let events = "AzureDiagnostics | where Category == 'TunnelDiagnosticLog' | project TimeGenerated, Event=OperationName, Peer=tostring(column_ifexists('remoteIP_s', '')), Why=tostring(column_ifexists('stateChangeReason_s', '')) | top 200 by TimeGenerated desc";
        // Every healthy negotiation also writes lines with `PreShared Key` and `Traffic Selector`, so only those of a failure are read.
        let failures = "AzureDiagnostics | where Category == 'IKEDiagnosticLog' | extend Said=tostring(column_ifexists('Message', '')) | extend Failed=Said startswith '(Error)' | where Failed or Said has 'Notify Message' or Said has 'closed for tunnelId' | extend Peer=extract(@'Remote\\]? ([0-9.]+)', 1, Said), Session=extract(@'\\{([0-9a-fA-F-]{36})\\}', 1, Said), Said=substring(replace_regex(Said, @'^.*(\\[ErrorMessage\\]|Local [0-9.:]+) *', ''), 0, 160) | summarize Times=dcount(Session), Since=min(TimeGenerated), Until=max(TimeGenerated) by Peer, Failed, Said | top 500 by Times desc";
        let routes = "AzureDiagnostics | where Category in ('RouteDiagnosticLog', 'GatewayDiagnosticLog') and OperationName in ('BgpConnectedEvent', 'BgpDisconnectedEvent', 'HostMaintenanceEvent', 'GatewayTenantPrimaryChanged') | summarize Times=count(), Until=max(TimeGenerated) by Event=OperationName | top 10 by Until desc";
        let ask = |query: &'static str| async move { crate::azure_log_observer::lines::query_one(id, query, span.0, span.1).await.map(|answer| rows_of(&answer)) };
        let (own, carried, lost_in, lost_out, peers, events, failures, routes) = tokio::join!(
            self.get(&own), self.split(id, "TunnelAverageBandwidth", "Average", step, span, each), self.split(id, "TunnelIngressPacketDropCount", "Total", step, span, each), self.split(id, "TunnelEgressPacketDropCount", "Total", step, span, each),
            self.split(id, "BgpPeerStatus", "Average", step, span, "BgpPeerAddress eq '*'"), ask(events), ask(failures), ask(routes),
        );
        found.notes.extend(not_read(&[
            ("the size of the gateway", own.as_ref().err()), ("what the tunnels carried", carried.as_ref().err()), ("lost packets coming in", lost_in.as_ref().err()), ("lost packets going out", lost_out.as_ref().err()),
            ("the state of BGP", peers.as_ref().err()),
            // When the whole log was not read, the note below says so once.
            ("failed negotiations", failures.as_ref().err().filter(|_| events.is_ok())), ("changes of BGP and maintenance", routes.as_ref().err().filter(|_| events.is_ok())),
        ]));
        if let Ok(own) = own {
            let own = &own["properties"];
            found.lines.push(format!("gateway {}: {} {}, {}, {}", last_part(id), text(own, "gatewayType"), own["sku"]["name"].as_str().unwrap_or("?"), if own["activeActive"] == true { "both instances active" } else { "one instance active, so a change of it interrupts the tunnels for up to a few minutes" }, text(own, "provisioningState")));
        }
        found.lines.extend(failure_lines(&failures.as_ref().map(Vec::clone).unwrap_or_default()));
        let all = events.as_ref().map(Vec::clone).unwrap_or_default();
        if !all.is_empty() {
            let down = all.iter().filter(|row| text(row, "Event") == "TunnelDisconnected").count();
            found.lines.push(format!("{down} disconnections and {} connections of tunnels in this span, the newest first:", all.len() - down));
            found.lines.extend(all.iter().take(MOST_EVENTS).map(|row| format!("{} {} {}{}", text(row, "TimeGenerated").get(..16).map(in_korea).unwrap_or_default(), text(row, "Event"), text(row, "Peer"), match text(row, "Why") { "" => String::new(), why => format!(": {why}") })));
        }
        found.lines.extend(routes.unwrap_or_default().iter().map(|row| format!("{}: {} times, last at {} (Korean time)", text(row, "Event"), row["Times"], text(row, "Until").get(..16).map(in_korea).unwrap_or_default())));
        let named = |part: &Part| format!("{} ({})", part.of.get("connectionname").cloned().unwrap_or_default(), part.of.get("remoteip").cloned().unwrap_or_default());
        found.lines.extend(carried.unwrap_or_default().iter().take(MOST).filter(|part| !part.points.is_empty()).map(|part| format!("carried by {}: mean {} bytes in a second", named(part), round(mean(part)))));
        for (parts, way) in [(lost_in, "coming in"), (lost_out, "going out")] {
            found.lines.extend(parts.unwrap_or_default().iter().filter(|part| mean(part) > 0.0).take(MOST).map(|part| format!("LOST PACKETS {way} on {}: {}", named(part), round(part.points.iter().map(|point| point.1).sum()))));
        }
        found.lines.extend(peers.unwrap_or_default().iter().filter(|part| !part.points.is_empty()).map(|part| {
            let (name, down) = (part.of.get("bgppeeraddress").cloned().unwrap_or_default(), part.points.iter().filter(|point| point.1 < 1.0).count());
            format!("{}BGP with {name}: {}", if part.points.last().is_some_and(|point| point.1 < 1.0) { "DOWN " } else { "" }, if down == 0 { String::from("up all the time") } else { format!("down in {down} of {} intervals", part.points.len()) })
        }));
        if let Err(why) = &events {
            found.notes.push(format!("the log of the gateway was not read: {}", plain_error(why, "").chars().take(160).collect::<String>()));
        } else if all.is_empty() && failures.as_ref().is_ok_and(Vec::is_empty) {
            found.notes.push(String::from("the gateway wrote nothing about its tunnels. Its diagnostic setting needs TunnelDiagnosticLog and IKEDiagnosticLog, otherwise when and why a tunnel broke is not known"));
        }
        found
    }

    async fn circuit(&self, id: &str, step: &str, span: (&str, &str)) -> Result<Found, String> {
        let each = "PeeringType eq '*' and Peer eq '*'";
        let own = format!("{id}?api-version={VERSION}");
        let (own, arp, bgp, came, went, dropped_in, dropped_out) = tokio::join!(
            self.get(&own), self.split(id, "ArpAvailability", "Average", step, span, each), self.split(id, "BgpAvailability", "Average", step, span, each),
            self.split(id, "BitsInPerSecond", "Maximum", step, span, ""), self.split(id, "BitsOutPerSecond", "Maximum", step, span, ""),
            self.split(id, "QosDropBitsInPerSecond", "Average", step, span, ""), self.split(id, "QosDropBitsOutPerSecond", "Average", step, span, ""),
        );
        let own = own?;
        let (mut found, own) = (Found::default(), &own["properties"]);
        let (ours, theirs) = (text(own, "circuitProvisioningState"), text(own, "serviceProviderProvisioningState"));
        let (provider, limit) = (&own["serviceProviderProperties"], own["serviceProviderProperties"]["bandwidthInMbps"].as_f64().unwrap_or(0.0));
        found.lines.push(format!("{}circuit {}: Azure side {ours}, provider side {theirs}{}; provider {} at {}, {limit} Mbps", if theirs == "Provisioned" && ours == "Enabled" { "" } else { "NOT READY: " }, last_part(id), if theirs == "Provisioned" { "" } else { " (the provider has to finish it with the service key)" }, text(provider, "serviceProviderName"), text(provider, "peeringLocation")));
        let peerings = own["peerings"].as_array().cloned().unwrap_or_default();
        found.lines.extend(peerings.iter().map(|one| { let own = &one["properties"]; format!("{}peering {}: {}, VLAN {}, AS {}, {} and {}", if own["state"] == "Enabled" { "" } else { "OFF " }, text(one, "name"), text(own, "state"), own["vlanId"], own["peerASN"], text(own, "primaryPeerAddressPrefix"), text(own, "secondaryPeerAddressPrefix")) }));
        if peerings.is_empty() {
            found.notes.push(String::from("the circuit has no peering, so no network is reached through it"));
        }
        found.notes.extend(not_read(&[
            ("the connection to the router (ARP)", arp.as_ref().err()), ("the exchange of routes (BGP)", bgp.as_ref().err()), ("the traffic into Azure", came.as_ref().err()), ("the traffic out of Azure", went.as_ref().err()),
            ("what was dropped into Azure", dropped_in.as_ref().err()), ("what was dropped out of Azure", dropped_out.as_ref().err()),
        ]));
        for (parts, what) in [(arp, "connection to the router (ARP)"), (bgp, "exchange of routes (BGP)")] {
            found.lines.extend(parts.unwrap_or_default().iter().filter(|part| !part.points.is_empty()).map(|part| path_line(what, part)));
        }
        for (parts, way) in [(came, "into Azure"), (went, "out of Azure")] {
            let points: Vec<(String, f64)> = parts.unwrap_or_default().into_iter().flat_map(|part| part.points).collect();
            if let Some(top) = points.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
                let (used, share) = (top.1 / 1e6, top.1 / 1e4 / limit.max(f64::MIN_POSITIVE));
                found.lines.push(format!("{}{way}: at most {} Mbps, {} % of the circuit, at {} (Korean time)", if limit > 0.0 && share >= BUSY { "FULL " } else { "" }, round(used), if limit > 0.0 { round(share).to_string() } else { String::from("?") }, in_korea(&top.0)));
            }
        }
        for (parts, way) in [(dropped_in, "into Azure"), (dropped_out, "out of Azure")] {
            found.lines.extend(parts.unwrap_or_default().iter().filter(|part| mean(part) > 0.0).map(|part| format!("DROPPED because the circuit was full, {way}: mean {} bits in a second", round(mean(part)))));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_says_its_state_and_never_its_key() {
        let sites = BTreeMap::from([(String::from("/s/lgw-a"), String::from("address 203.0.113.4, its networks [\"10.1.0.0/16\"]"))]);
        let one = json!({"name": "cn-a", "properties": {"connectionStatus": "NotConnected", "connectionType": "IPsec", "connectionProtocol": "IKEv2", "sharedKey": "do-not-show", "provisioningState": "Succeeded", "localNetworkGateway2": {"id": "/s/LGW-A"},
            "tunnelConnectionStatus": [{"tunnel": "cn-a_203.0.113.4", "connectionStatus": "NotConnected", "ingressBytesTransferred": 0, "egressBytesTransferred": 5, "lastConnectionEstablishedUtcTime": "01/02/2027 6:10:11"}]}});
        let line = connection_line(&one, &sites);
        assert!(line.starts_with("NOT CONNECTED: connection cn-a to LGW-A (address 203.0.113.4") && line.contains("last established 01-02 15:10") && !line.contains("do-not-show"), "{line}");
        let fine = connection_line(&json!({"name": "b", "properties": {"connectionStatus": "Connected", "provisioningState": "Updating", "enableBgp": true}}), &sites);
        assert!(fine.starts_with("connection b to ?: Connected") && fine.contains("BGP on, change Updating"), "{fine}");
    }

    #[test]
    fn the_same_failure_is_one_line_with_its_meaning() {
        let row = |said: &str, times: i64, since: &str| json!({"Peer": "203.0.113.4", "Said": said, "Failed": said.starts_with("The") || said.starts_with("IKE"), "Times": times, "Since": since, "Until": "2027-01-02T03:00:00Z"});
        let lines = failure_lines(&[row("notify AUTHENTICATION_FAILED a", 3, "2027-01-02T01:00:00Z"), row("notify AUTHENTICATION_FAILED b", 2, "2027-01-02T00:00:00Z"), row("No proposal: NO_PROPOSAL_CHOSEN", 1, "2027-01-02T01:00:00Z"), row("Notify Message - hello", 90, "2027-01-02T01:00:00Z"), row("IKE authentication credentials are unacceptable", 1, "2027-01-02T01:00:00Z"), row("The sky fell", 1, "2027-01-02T01:00:00Z")]);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].contains("the shared key is not the same on both sides (6 attempts from 01-02 09:00 to 01-02 12:00") && lines.iter().any(|line| line.contains("failed: The sky fell")), "{}", lines[0]);
    }

    #[test]
    fn a_path_says_when_it_was_away_and_whether_it_still_is() {
        let part = |values: &[f64]| Part { of: BTreeMap::from([(String::from("peeringtype"), String::from("Private")), (String::from("peer"), String::from("Primary"))]), points: values.iter().enumerate().map(|(n, value)| (format!("2027-01-02T0{n}:00"), *value)).collect() };
        assert_eq!(path_line("x", &part(&[100.0, 100.0])), "x of Private (Primary): answered all the time");
        let away = path_line("x", &part(&[100.0, 0.0, 50.0]));
        assert!(away.starts_with("INTERRUPTED x of Private (Primary): 50 % of the time, away first at 01-02 10:00 and last at 01-02 11:00") && away.ends_with("STILL AWAY"), "{away}");
    }
}
