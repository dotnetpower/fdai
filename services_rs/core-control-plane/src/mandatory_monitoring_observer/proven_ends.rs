// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ends open alerts when a record of Azure proves that they are over or were never right.
//!
//! - An alert about something that is open to the internet ends when Azure reported the deletion of that
//!   resource after the alert and the inventory no longer holds it. A removed rule of a resource that is
//!   still there proves nothing: removing it is what an intruder would do.
//! - A signature reports every role assignment as an administrator role while the control for roles does
//!   not read. Such an alert ends when the inventory saw the role and it is a known one that the control
//!   does not report. An unknown role, a custom one and one with administrator rights stay.
//!
//! Alerts about an act, such as a deletion, stay for a person, and so does everything without a proof. The
//! alert, its severity and its history are kept, and the reason is written into it.

use super::*;
use crate::operational_alert_dispatcher::OPERATIONAL_ALERT_NOTIFY_CHANNEL;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::roles_without_admin_rights;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};

const EVERY: Duration = Duration::from_secs(3_600);
/// The first look waits until the inventory was read after a start.
const FIRST: Duration = Duration::from_secs(300);

/// Alerts of these kinds say that a resource can be reached from the internet. The control must be the only
/// one in the alert, or the others must be of this list too.
const EXPOSURES: &str = "'fdai.mon.al-10', 'fdai.mon.al-11', 'fdai.mon.al-18', 'fdai.mon.pq-02'";

/// Ends the alerts of `proven`, a query for the keys in a column `key`, and returns how many they were.
fn end_sql(proven: &str, reason: &str) -> String {
    format!(
        "WITH proven AS ({proven}), \
         ended AS (UPDATE state_kv SET updated_at = clock_timestamp(), \
             value = value || jsonb_build_object('state', 'resolved', 'resolved_reason', {}::text, 'resolved_at', \
               to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
           WHERE key IN (SELECT key FROM proven) AND COALESCE(value->>'state', 'open') = 'open' \
           RETURNING value->>'alert_id' AS id), \
         told AS MATERIALIZED (SELECT pg_notify({}, jsonb_build_object('alert_id', id, 'state', 'resolved')::text) FROM ended) \
         SELECT count(*) FROM told",
        pg_quote_literal(reason),
        pg_quote_literal(OPERATIONAL_ALERT_NOTIFY_CHANNEL),
    )
}

/// A day passes before an alert ends, so that a person sees what was open only for a short time. ARM IDs
/// and neutral IDs name a resource in two ways, so both become `scope-<hash>/resource-group/...` first.
fn deleted_exposures_sql() -> String {
    format!(
        "WITH asked AS (SELECT key, value->>'detected_at' AS seen, lower(value->>'resource') AS ref FROM state_kv \
             WHERE key LIKE 'runtime:operational-alert:%' AND COALESCE(value->>'state', 'open') = 'open' \
               AND COALESCE(value->>'disposition', '') <> 'promoted' \
               AND value->>'surface' = 'mandatory_monitoring_observer' AND value->>'category' IN ({EXPOSURES}) \
               AND value->>'detected_at' < to_char((now() - interval '1 day') AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
               AND value->>'observation' !~ '(also_attempted_on|sample_resources)=' \
               AND NOT EXISTS (SELECT 1 FROM regexp_matches(value->>'observation', 'also_controls=([^];]*)', 'g') list, \
                 unnest(string_to_array(list[1], ',')) other WHERE 'fdai.mon.' || trim(other) NOT IN ({EXPOSURES}))), \
         named AS (SELECT key, seen, CASE WHEN ref LIKE '/subscriptions/%' \
             THEN 'scope-' || left(encode(sha256(convert_to(split_part(ref, '/', 3), 'UTF8')), 'hex'), 16) || '/' \
               || regexp_replace(ref, '^/subscriptions/[^/]+/resourcegroups/', 'resource-group/') \
             ELSE ref END AS id FROM asked), \
         placed AS MATERIALIZED (SELECT key, seen, array_to_string((string_to_array(id, '/'))[1:7], '/') AS host FROM named \
             WHERE id ~ '^scope-[0-9a-f]+/resource-group/[^/]+/providers/[^/]+/[^/]+/[^/]+'), \
         deleted AS MATERIALIZED (SELECT change.id, max(change.at) AS at FROM ( \
             SELECT lower(COALESCE(NULLIF(properties->>'target_resource_id', ''), properties->>'target_ref')) AS id, \
               COALESCE(NULLIF(properties->>'effective_at', ''), \
                 to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) AS at \
             FROM ontology_resource WHERE object_type = 'Change' \
               AND 'arm.resourcechange.delete' IN (properties->>'type', properties->>'change_kind')) change \
             WHERE change.id IN (SELECT host FROM placed) GROUP BY change.id) \
         SELECT placed.key FROM placed JOIN deleted ON deleted.id = placed.host AND deleted.at >= placed.seen \
         WHERE NOT EXISTS (SELECT 1 FROM ontology_resource WHERE object_type = 'Resource' \
             AND lower(id) = placed.host) \
           AND EXISTS (SELECT 1 FROM ontology_resource WHERE object_type = 'Resource' AND updated_at > now() - interval '1 day')"
    )
}

/// The role of an assignment never changes, so one read of the inventory is enough.
fn ordinary_roles_sql(roles: &[&str]) -> String {
    let roles: Vec<String> = roles.iter().map(|role| pg_quote_literal(role)).collect();
    format!(
        "WITH asked AS MATERIALIZED (SELECT key, value->>'resource' AS id FROM state_kv \
             WHERE key LIKE 'runtime:operational-alert:%' AND COALESCE(value->>'state', 'open') = 'open' \
               AND COALESCE(value->>'disposition', '') <> 'promoted' \
               AND value->>'surface' = 'azure_log_observer' AND value->>'category' = 'activity_threat_hit' \
               AND starts_with(value->>'vector', 'Activity Threat MITRE-CLOUD-IAM-007: ') \
               AND lower(value->>'resource') LIKE '%/microsoft.authorization/roleassignments/%') \
         SELECT asked.key FROM asked JOIN inventory_observation_journal seen \
           ON seen.subject_kind = 'object' AND seen.subject_ref IN (asked.id, lower(asked.id)) \
             AND seen.source_identity = 'fdai.delivery.azure_inventory_observer' AND seen.observation_kind = 'full' \
         GROUP BY asked.key HAVING bool_and(COALESCE(lower(regexp_replace( \
             seen.properties #>> '{{properties,properties,roleDefinitionId}}', '^.*/', '')) IN ({}), false))",
        roles.join(", ")
    )
}

impl MandatoryMonitoringObserverState {
    pub(super) async fn keep_ending_proven_alerts(self) {
        tokio::time::sleep(FIRST).await;
        loop {
            let ended = match self.persistence.pg_config() {
                Some(config) => end_proven_alerts(config, &self.config.policy).await,
                None => return,
            };
            match ended {
                Ok(0) => {}
                Ok(ended) => eprintln!("[mandatory-monitoring-observer] {ended} alerts ended, because a record of Azure proves it"),
                Err(err) => eprintln!("[mandatory-monitoring-observer] alerts that are over were not ended: {err}"),
            }
            tokio::time::sleep(EVERY).await;
        }
    }
}

async fn end_proven_alerts(config: &PgConnectionConfig, policy: &MandatoryMonitoringPolicy) -> Result<u64, String> {
    let mut sql = vec![end_sql(&deleted_exposures_sql(), "the_resource_was_deleted")];
    let roles = roles_without_admin_rights(policy);
    if !roles.is_empty() {
        sql.push(end_sql(&ordinary_roles_sql(&roles), "the_role_has_no_admin_rights"));
    }
    let mut client = PgWireClient::checkout_pooled(config).await?;
    let mut ended = 0;
    for sql in &sql {
        let answer = client.simple_query(sql).await?;
        ended += answer.rows.first().and_then(|row| row.first()?.as_deref()?.parse::<u64>().ok()).unwrap_or(0);
    }
    PgWireClient::checkin_pooled(config, client).await;
    Ok(ended)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_database::with_test_database;

    const SCOPE: &str = "scope-0000000000000001/resource-group/rg/providers/microsoft.network";
    const ROLE: &str = "scope-0000000000000001/providers/microsoft.authorization/roleassignments";

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_what_azure_proves_to_be_over_ends() {
        with_test_database(|db| async move {
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
            let mut sql = String::from("BEGIN; ");
            let mut alert = |id: &str, kind: &str, resource: &str, text: &str, more: Value| {
                let is_role = kind == "activity_threat_hit";
                let mut value = json!({
                    "alert_id": id, "state": "open", "category": kind, "resource": resource, "observation": text, "severity": "critical",
                    "surface": if is_role { "azure_log_observer" } else { "mandatory_monitoring_observer" },
                    "vector": "Activity Threat MITRE-CLOUD-IAM-007: Global Admin", "detected_at": "2026-01-01T00:00:00Z",
                });
                value.as_object_mut().expect("object").extend(more.as_object().expect("object").clone());
                sql.push_str(&format!(
                    "INSERT INTO state_kv (key, value) VALUES ({}, {}::jsonb); ",
                    pg_quote_literal(&format!("runtime:operational-alert:{id}")),
                    pg_quote_literal(&value.to_string())
                ));
            };
            let gone = format!("{SCOPE}/networksecuritygroups/gone");
            let none = json!({});
            alert("ends-self", "fdai.mon.al-10", &gone.to_uppercase().replace("SCOPE", "scope"), "x [actor=a; also_controls=pq-02]", none.clone());
            alert("ends-rule", "fdai.mon.pq-02", &format!("{gone}/securityrules/any"), "x [actor=a]", none.clone());
            alert("today", "fdai.mon.al-10", &gone, "x", json!({"detected_at": format_utc_rfc3339_now()}));
            alert("with-key", "fdai.mon.al-10", &gone, "x [actor=a; also_controls=pq-02,al-21]", none.clone());
            alert("with-others", "fdai.mon.al-10", &gone, "x [actor=a; also_attempted_on=b]", none.clone());
            alert("promoted", "fdai.mon.al-10", &gone, "x", json!({"disposition": "promoted"}));
            alert("an-act", "fdai.mon.al-25", &gone, "x", none.clone());
            // The group is there and only its rule is gone.
            alert("still-there", "fdai.mon.al-10", &format!("{SCOPE}/networksecuritygroups/here/securityrules/any"), "x", none.clone());
            alert("made-again", "fdai.mon.al-10", &format!("{SCOPE}/publicipaddresses/again"), "x", none.clone());
            alert("not-reported", "fdai.mon.al-10", &format!("{SCOPE}/publicipaddresses/unseen"), "x", none.clone());
            alert("deleted-before", "fdai.mon.al-10", &format!("{SCOPE}/publicipaddresses/before"), "x", none.clone());
            for role in ["reader", "owner", "custom", "unread", "hint"] {
                alert(role, "activity_threat_hit", &format!("{ROLE}/{role}"), "x", none.clone());
            }
            alert("another-threat", "activity_threat_hit", &format!("{ROLE}/reader"), "x", json!({"vector": "Activity Threat MITRE-CLOUD-IAM-006: x"}));

            sql.push_str(
                "INSERT INTO ontology_object_type (name, version, key_field, properties) \
                 VALUES ('Change', '1', 'id', '{}'), ('Resource', '1', 'id', '{}') ON CONFLICT DO NOTHING; ",
            );
            for (name, at) in [
                ("networksecuritygroups/gone", "2026-01-01T09:00:00Z"),
                ("networksecuritygroups/here/securityrules/any", "2026-01-01T09:00:00Z"),
                ("publicipaddresses/again", "2026-01-01T09:00:00Z"),
                ("publicipaddresses/before", "2025-12-31T09:00:00Z"),
            ] {
                sql.push_str(&format!(
                    "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('change-{name}', 'Change', \
                     '{{\"type\": \"arm.resourcechange.delete\", \"target_ref\": \"{SCOPE}/{name}\", \"effective_at\": \"{at}\"}}'); "
                ));
            }
            for name in ["networksecuritygroups/here", "publicipaddresses/again"] {
                sql.push_str(&format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{SCOPE}/{name}', 'Resource', '{{}}'); "));
            }
            sql.push_str("COMMIT;");
            client.simple_query(&sql).await.expect("alerts and resources");

            for (name, role, source, kind) in [
                ("reader", "ACDD72A7-3385-48ef-bd42-f606fba81ae7", "fdai.delivery.azure_inventory_observer", "full"),
                ("owner", "8e3af657-a8ff-443c-a75c-2fe8c4bcb635", "fdai.delivery.azure_inventory_observer", "full"),
                ("custom", "00000000-0000-0000-0000-000000000001", "fdai.delivery.azure_inventory_observer", "full"),
                ("hint", "acdd72a7-3385-48ef-bd42-f606fba81ae7", "fdai.delivery.azure_log_observer", "partial"),
            ] {
                let row = journal_row_sql(name, role, source, kind);
                client.simple_query(&row).await.expect("a read of the inventory");
            }

            let policy = MandatoryMonitoringPolicy::default();
            assert_eq!(end_proven_alerts(&db.cfg, &policy).await, Ok(3));
            let ended = client
                .simple_query(
                    "SELECT value->>'alert_id', value->>'resolved_reason', value->>'severity' FROM state_kv \
                     WHERE key LIKE 'runtime:operational-alert:%' AND value->>'state' = 'resolved' ORDER BY 1",
                )
                .await
                .expect("ended alerts")
                .rows;
            let ended: Vec<Vec<&str>> = ended.iter().map(|row| row.iter().map(|cell| cell.as_deref().unwrap_or("")).collect()).collect();
            assert_eq!(
                ended,
                [
                    ["ends-rule", "the_resource_was_deleted", "critical"],
                    ["ends-self", "the_resource_was_deleted", "critical"],
                    ["reader", "the_role_has_no_admin_rights", "critical"],
                ]
            );
            assert_eq!(end_proven_alerts(&db.cfg, &policy).await, Ok(0), "each alert ends once");
        })
        .await;
    }

    fn journal_row_sql(name: &str, role: &str, source: &str, kind: &str) -> String {
        let digest = format!("sha256:{}", fdai_contracts::digest::sha256_hex_raw(name.as_bytes()));
        let is_full = kind == "full";
        let at = "2026-01-01T00:00:00Z";
        format!(
            "INSERT INTO inventory_observation_journal (observation_id, content_digest, schema_version, \
               idempotency_key, subject_kind, observation_kind, mutation_kind, subject_ref, subject_type, \
               properties, properties_complete, links_complete, tombstone_confirmed, \
               source_identity, source_event_id, source_revision, effective_at, observed_at, evidence_cutoff, recorded_at, ingested_at) \
             VALUES ('{digest}', '{digest}', '1.0.0', '{name}', 'object', '{kind}', 'upsert', '{ROLE}/{name}', 'authorization.role-assignment', \
               '{{\"properties\": {{\"properties\": {{\"roleDefinitionId\": \"/providers/Microsoft.Authorization/RoleDefinitions/{role}\"}}}}}}', \
               {is_full}, false, false, '{source}', '{name}', 'live', '{at}', '{at}', '{at}', '{at}', '{at}')"
        )
    }
}
