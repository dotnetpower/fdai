// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts about inbound network security group rules that open a management or database port to the
//! internet. Every rule has an alert of its own, which ends when the rule is gone or no longer open.

use crate::operational_alert_dispatcher::{AlertSeverity, OperationalAlertEvent};
use crate::standing_alerts::{keep_standing_alerts, short_name, Sent, Standing};
use fdai_domain_core::inbound_rules::inbound_rules;
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{self, Value};
use std::collections::BTreeSet;

const ALERT_SOURCE: &str = "observation_campaign_collectors";
const KIND: &str = "nsg_risky_port";
/// SSH, SQL Server, RDP, PostgreSQL and Redis.
const RISKY_PORTS: [u16; 5] = [22, 1433, 3389, 5432, 6379];
const RDP: u16 = 3389;

/// One network security group as the inventory stores it.
pub(crate) struct GroupRead {
    pub id: String,
    /// The stored rules are recent enough to prove that a rule is gone.
    pub is_fresh: bool,
    /// `None` when the inventory has no rules for this group, which is not the same as no rules.
    pub rules: Option<Value>,
}

#[derive(Default)]
pub(crate) struct NetworkRead {
    /// The inventory was read recently, so a group that it does not list is gone.
    pub is_inventory_fresh: bool,
    pub groups: Vec<GroupRead>,
}

/// One rule that lets the whole internet in.
struct OpenRule {
    name: String,
    priority: u64,
    protocol: String,
    ports: BTreeSet<u16>,
    is_every_port: bool,
}

fn open_rules(rules: &Value) -> Vec<OpenRule> {
    let inbound = inbound_rules(rules);
    inbound
        .iter()
        .filter(|rule| rule.is("access", "allow") && rule.is_from_anywhere())
        .filter_map(|rule| {
            let ports: BTreeSet<u16> = RISKY_PORTS
                .into_iter()
                // Only RDP also runs over UDP.
                .filter(|port| rule.opens(&inbound, "tcp", *port) || (*port == RDP && rule.opens(&inbound, "udp", *port)))
                .collect();
            (!ports.is_empty()).then(|| OpenRule {
                name: rule.name.to_string(),
                priority: rule.priority(),
                protocol: rule.text("protocol").to_ascii_uppercase(),
                is_every_port: ports.len() == RISKY_PORTS.len() && rule.port_ranges().contains(&(0, u16::MAX)),
                ports,
            })
        })
        .collect()
}

/// Reads the network security groups from the inventory.
pub(crate) async fn read_groups(cfg: &PgConnectionConfig) -> Result<NetworkRead, String> {
    let sql = "WITH inv_fresh AS ( \
                   SELECT EXISTS ( \
                       SELECT 1 FROM state_kv \
                       WHERE key = 'observation-campaign:source:inventory' \
                         AND updated_at >= NOW() - INTERVAL '6 hours' \
                         AND (COALESCE(value->>'status', '') = 'healthy' \
                              OR value->'deep_scan'->>'status' IN ('healthy', 'partial')) \
                   ) AS ok \
               ) \
               SELECT inv_fresh.ok, r.id, inv_fresh.ok OR r.updated_at >= NOW() - INTERVAL '6 hours', \
                      COALESCE(r.properties->'properties'->'properties'->'securityRules', r.properties->'properties'->'securityRules')::text \
               FROM inv_fresh LEFT JOIN ontology_resource r \
                 ON r.object_type = 'Resource' AND r.properties->>'type' = 'network.nsg' ORDER BY r.id";
    let answer = PgWireClient::query_once(cfg, sql).await?;
    let mut read = NetworkRead::default();
    for row in answer.rows {
        let cell = |column: usize| row.get(column).cloned().flatten();
        read.is_inventory_fresh = cell(0).as_deref() == Some("t");
        if let Some(id) = cell(1) {
            let rules = cell(3).and_then(|raw| serde_json::from_str::<Value>(&raw).ok()).filter(Value::is_array);
            read.groups.push(GroupRead { id, is_fresh: cell(2).as_deref() == Some("t"), rules });
        }
    }
    Ok(read)
}

impl NetworkRead {
    /// Groups with at least one open rule.
    pub(crate) fn open_groups(&self) -> u64 {
        self.groups.iter().filter(|group| group.rules.as_ref().is_some_and(|rules| !open_rules(rules).is_empty())).count() as u64
    }

    fn standing(&self, now_iso: &str) -> Vec<Standing> {
        let mut all = Vec::new();
        for group in &self.groups {
            for rule in group.rules.as_ref().map(open_rules).unwrap_or_default() {
                let listed = rule.ports.iter().map(u16::to_string).collect::<Vec<_>>();
                let ports = if rule.is_every_port { String::from("every port") } else { format!("port {}", listed.join(", ")) };
                let protocol = if rule.protocol == "TCP" || rule.protocol == "UDP" { rule.protocol.as_str() } else { "any protocol" };
                let name = if rule.name.is_empty() { "without a name" } else { &rule.name };
                let event = OperationalAlertEvent {
                    source: String::from(ALERT_SOURCE),
                    alert_kind: String::from(KIND),
                    severity: AlertSeverity::High,
                    subscription_id: group.id.split('/').next().unwrap_or("").to_string(),
                    resource_id: group.id.clone(),
                    title: format!("Risky port open to the internet: rule {name}"),
                    summary: format!("Inbound rule {name} (priority {}) lets any internet address reach {ports} over {protocol}.", rule.priority),
                    recommended_guard: Some(String::from("zero_trust_nsg_guard")),
                    evidence_digest: evidence(&group.id),
                    observed_at: now_iso.to_string(),
                };
                all.push(Standing {
                    event,
                    part: rule.name.clone(),
                    occurrence: None,
                    reach: listed,
                    group_title: "Risky ports open to the internet",
                    line: format!("{}: rule {name}, {ports}", short_name(&group.id)),
                });
            }
        }
        all
    }

    /// Whether an open alert whose rule is not open any more is over. What was not read proves nothing.
    fn is_over(&self, evidence_digest: &str) -> bool {
        // Before each rule had an alert, one alert counted the groups.
        if evidence_digest.starts_with("nsg-risky:") {
            return self.is_inventory_fresh;
        }
        let known = evidence_digest.split('#').next().unwrap_or(evidence_digest);
        match self.groups.iter().find(|group| evidence(&group.id) == known) {
            Some(group) => group.is_fresh && group.rules.is_some(),
            None => self.is_inventory_fresh,
        }
    }
}

fn evidence(group: &str) -> String {
    let digest = fdai_contracts::digest::sha256_prefixed_hex(group.as_bytes());
    format!("nsg-rule:{}", &digest[7..23])
}

/// Raises and ends the alerts about open rules, and returns those that people get now.
pub(crate) async fn apply_network(client: &mut PgWireClient, read: &NetworkRead, now_iso: &str) -> Result<Vec<Sent>, String> {
    keep_standing_alerts(client, ALERT_SOURCE, &[KIND], read.standing(now_iso), |_, evidence| read.is_over(evidence)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operational_alert_dispatcher::forget_sent_alert;
    use crate::standing_alerts::chat_signals;
    use crate::test_database::{with_test_database, TestDatabase};
    use fdai_http_runtime::serde_json::json;
    use std::collections::BTreeMap;

    fn rule(name: &str, priority: u64, access: &str, source: &str, ports: &str) -> Value {
        json!({"name": name, "properties": {"access": access, "direction": "Inbound", "priority": priority, "protocol": "Tcp",
            "sourceAddressPrefix": source, "sourcePortRange": "*", "destinationAddressPrefix": "*", "destinationPortRange": ports}})
    }

    fn allow(name: &str, ports: &str) -> Value {
        rule(name, 200, "Allow", "*", ports)
    }

    fn with(mut rule: Value, field: &str, value: Value) -> Value {
        rule["properties"][field] = value;
        rule
    }

    fn open(rules: &[Value]) -> Vec<(String, Vec<u16>)> {
        open_rules(&json!(rules)).into_iter().map(|rule| (rule.name, rule.ports.into_iter().collect())).collect()
    }

    #[test]
    fn every_way_to_write_an_open_port_is_found() {
        let ports = |rule: Value| open(&[rule]).pop().map(|(_, ports)| ports).unwrap_or_default();
        assert_eq!(ports(allow("a", "22")), [22]);
        assert_eq!(ports(allow("a", "20-30")), [22]);
        assert_eq!(ports(allow("a", "*")), RISKY_PORTS);
        assert_eq!(ports(with(allow("a", ""), "destinationPortRanges", json!(["443", "3380-3390", "5432"]))), [3389, 5432]);
        assert_eq!(ports(with(rule("a", 1, "Allow", "", "22"), "sourceAddressPrefixes", json!(["192.0.2.0/24", "0.0.0.0/0"]))), [22]);
        assert_eq!(ports(rule("a", 1, "Allow", "Internet", "22")), [22]);
        assert_eq!(ports(with(allow("a", "*"), "protocol", json!("Udp"))), [3389]);
        for safe in [
            allow("a", "443"),
            rule("a", 1, "Allow", "192.0.2.0/24", "22"),
            rule("a", 1, "Allow", "VirtualNetwork", "22"),
            rule("a", 1, "Deny", "*", "22"),
            with(allow("a", "22"), "direction", json!("Outbound")),
            with(allow("a", "*"), "protocol", json!("Icmp")),
        ] {
            assert!(ports(safe.clone()).is_empty(), "{safe}");
        }
    }

    #[test]
    fn only_an_earlier_rule_that_keeps_everybody_out_closes_a_port() {
        let left = |deny: Value| open(&[deny, allow("open", "22")]).len();
        assert_eq!(left(rule("deny", 100, "Deny", "*", "22")), 0);
        assert_eq!(left(rule("deny", 100, "Deny", "Internet", "*")), 0);
        assert_eq!(left(rule("deny", 300, "Deny", "*", "22")), 1, "it comes later");
        assert_eq!(left(rule("deny", 100, "Deny", "192.0.2.0/24", "22")), 1);
        assert_eq!(left(rule("deny", 100, "Deny", "0.0.0.0/0", "22")), 1, "IPv6 still gets in");
        assert_eq!(left(with(rule("deny", 100, "Deny", "*", "22"), "protocol", json!("Udp"))), 1);
        assert_eq!(left(with(rule("deny", 100, "Deny", "*", "22"), "destinationAddressPrefix", json!("192.0.2.4"))), 1);
        assert_eq!(open(&[rule("deny", 100, "Deny", "*", "22"), allow("open", "22-3389")]), [(String::from("open"), vec![1433, 3389])]);
    }

    fn group(name: &str, rules: &[Value]) -> GroupRead {
        let id = format!("{name}/networksecuritygroups/nsg-example");
        GroupRead { id: format!("scope-example-{id}"), is_fresh: true, rules: Some(json!(rules)) }
    }

    fn read(groups: Vec<GroupRead>) -> NetworkRead {
        NetworkRead { is_inventory_fresh: true, groups }
    }

    async fn cycle(db: &TestDatabase, read: &NetworkRead, minute: u32) -> Vec<Sent> {
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
        // Core may start again at any time, so nothing here may depend on its memory.
        for item in read.standing("") {
            forget_sent_alert(&item.event, &item.part);
        }
        apply_network(&mut client, read, &format!("2026-12-30T09:{minute:02}:00Z")).await.expect("cycle")
    }

    async fn count(db: &TestDatabase, state: &str) -> usize {
        let sql = format!("SELECT 1 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'state' = '{state}'");
        db.query(&sql).await.len()
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn every_open_rule_has_a_record_and_only_new_exposure_is_told() {
        with_test_database(|db| async move {
            db.query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ('runtime:operational-alert:old', '{{\"alert_id\": \"old\", \"state\": \"open\", \
                 \"surface\": \"{ALERT_SOURCE}\", \"category\": \"{KIND}\", \"evidence_digest\": \"nsg-risky:1\"}}', now())"
            ))
            .await;
            let names = BTreeMap::from([(String::from("scope-example-one"), String::from("Example production"))]);
            let two = || group("one", &[allow("ssh", "22"), allow("rdp", "3389")]);
            let sent = cycle(&db, &read(vec![two(), group("two", &[allow("ssh", "22")])]), 1).await;
            assert_eq!(sent.len(), 3);
            let signals = chat_signals(&sent, &names, "next");
            assert_eq!(signals.len(), 2, "one message for each subscription");
            assert_eq!(signals[0].title, "Risky ports open to the internet (2)");
            assert_eq!(signals[0].body, "Subscription: Example production\n- nsg-example: rule ssh, port 22\n- nsg-example: rule rdp, port 3389");
            assert_eq!((count(&db, "open").await, count(&db, "resolved").await), (3, 1), "the count alert ends");

            let one = |rules: &[Value]| read(vec![group("one", rules), group("two", &[allow("ssh", "22")])]);
            assert!(cycle(&db, &read(vec![two(), group("two", &[allow("ssh", "22")])]), 2).await.is_empty(), "nothing changed");
            // A new rule next to known ones, also after a check, and a rule that opens more than before.
            db.query("UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\"}' WHERE value->>'state' = 'open'").await;
            let sent = cycle(&db, &one(&[allow("ssh", "22"), allow("rdp", "3389"), allow("db", "5432")]), 3).await;
            assert_eq!(sent.iter().map(|sent| sent.event.title.rsplit(' ').next().unwrap_or("")).collect::<Vec<_>>(), ["db"]);
            assert_eq!(cycle(&db, &one(&[allow("ssh", "*"), allow("rdp", "3389"), allow("db", "5432")]), 4).await.len(), 1);
            assert!(cycle(&db, &one(&[allow("ssh", "22"), allow("rdp", "3389"), allow("db", "5432")]), 5).await.is_empty(), "less is open");

            // What was not read proves nothing. A rule that is gone ends its own alert only.
            let mut unread = one(&[]);
            unread.groups[0].rules = None;
            cycle(&db, &unread, 6).await;
            let mut stale = one(&[]);
            stale.groups[0].is_fresh = false;
            cycle(&db, &stale, 6).await;
            cycle(&db, &NetworkRead::default(), 6).await;
            assert_eq!(count(&db, "resolved").await, 1);
            cycle(&db, &one(&[allow("ssh", "22"), allow("db", "5432")]), 7).await;
            assert_eq!(count(&db, "resolved").await, 2);
            assert_eq!(cycle(&db, &one(&[allow("ssh", "22"), allow("rdp", "3389"), allow("db", "5432")]), 8).await.len(), 1, "it is open again");
            cycle(&db, &read(Vec::new()), 9).await;
            assert_eq!(count(&db, "resolved").await, 5, "the groups are gone");
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_inventory_shows_which_groups_were_read() {
        with_test_database(|db| async move {
            let stored = |id: &str, properties: Value, age: &str| {
                let properties = json!({"type": "network.nsg", "properties": properties}).to_string();
                format!("INSERT INTO ontology_resource (id, object_type, properties, updated_at) VALUES ('{id}', 'Resource', '{properties}', now() - interval '{age}')")
            };
            db.query(&stored("scope-x/a", json!({"properties": {"securityRules": [allow("ssh", "22")]}}), "1 hour")).await;
            db.query(&stored("scope-x/b", json!({"properties": {}}), "1 day")).await;
            let read = read_groups(&db.cfg).await.expect("read");
            assert!(!read.is_inventory_fresh);
            assert_eq!(read.groups.iter().map(|g| (g.is_fresh, g.rules.is_some())).collect::<Vec<_>>(), [(true, true), (false, false)]);
            assert_eq!(read.open_groups(), 1);
            db.query("INSERT INTO state_kv (key, value, updated_at) VALUES ('observation-campaign:source:inventory', '{\"status\": \"healthy\"}', now())").await;
            db.query("DELETE FROM ontology_resource").await;
            let read = read_groups(&db.cfg).await.expect("read");
            assert!(read.is_inventory_fresh && read.groups.is_empty());
        })
        .await;
    }
}
