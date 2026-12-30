// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ends a service incident after a change for it worked, as an independent observation shows.
//!
//! Thor carries the change out, and Heimdall looks for its effect later. Only both together end the
//! incident. The link between the two is never guessed. A change belongs to an incident because a
//! person asked for it on that incident, or because it fixes the finding that a person promoted.
//!
//! An incident that Azure reported ends when Azure reports recovery, and a security incident ends
//! only by a person, so neither of them is decided here.

use super::canonical_incident_projection::{incident_transition_envelope, IncidentEnd};
use super::incident_promotion::{text_cell, EvidenceAlert, EvidenceIncident};
use super::*;
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;

/// Runs that one incident is compared with, newest first.
const MAX_RUNS: usize = 200;

/// The newest version of a run that belongs to an incident, and what Heimdall saw of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct LinkedRun {
    run_id: String,
    state: String,
    mode: String,
    action_type: String,
    resource_ref: String,
    finding_id: String,
    execution_id: String,
    /// A drill or a rehearsal. It tests FDAI and repairs nothing.
    is_practice: bool,
    changed_at_s: i64,
    executed_at_s: Option<i64>,
    observation_id: String,
    outcome: String,
    health: String,
    observer: String,
    observed_at: String,
    observed_at_s: Option<i64>,
}

impl LinkedRun {
    /// The run changed the resource, or somebody still expects that from it.
    fn counts(&self) -> bool {
        self.mode == "enforce"
            && !self.is_practice
            && !matches!(self.state.as_str(), "recorded" | "rejected" | "expired" | "superseded")
    }

    fn is_verified(&self) -> bool {
        self.state == "succeeded"
            && self.outcome == "verified"
            && matches!(self.health.as_str(), "healthy" | "not_affected")
            && !self.observation_id.is_empty()
    }

    /// Whether this verified run shows that the condition behind `alert` is over.
    fn settles(&self, alert: &EvidenceAlert, finding_is_resolved: bool) -> bool {
        // A sighting after the change means that the change did not help.
        let seen_since = match (parse_rfc3339_epoch_secs(&alert.detected_at), self.executed_at_s) {
            (Some(seen), Some(executed)) => seen > executed,
            _ => true,
        };
        let same_resource =
            !alert.resource_ref.is_empty() && alert.resource_ref.eq_ignore_ascii_case(&self.resource_ref);
        if seen_since {
            false
        } else if alert.finding_id.is_empty() {
            // Without a finding, only new measurements show that the resource works again.
            same_resource && self.health == "healthy"
        } else {
            finding_is_resolved && (self.finding_id == alert.finding_id || same_resource)
        }
    }
}

/// The run that ends the incident, or `None` while something about it is open or not proven.
fn proof<'a>(
    alerts: &[(&EvidenceAlert, bool)],
    runs: &'a [LinkedRun],
    incident: &EvidenceIncident,
) -> Option<&'a LinkedRun> {
    let mut seen = BTreeSet::new();
    // A later attempt replaces an earlier one of the same kind.
    let newest: Vec<&LinkedRun> = runs
        .iter()
        .filter(|run| run.counts() && run.changed_at_s >= incident.opened_at_s)
        .filter(|run| seen.insert((run.resource_ref.to_ascii_lowercase(), &run.action_type)))
        .collect();
    if alerts.is_empty() || !newest.iter().all(|run| run.is_verified()) {
        return None;
    }
    // A person who set the state after the observation knew it, so that decision stays.
    let fresh = |run: &&&LinkedRun| run.observed_at_s.is_some_and(|at| at > incident.changed_at_s);
    let settled = alerts.iter().all(|(alert, resolved)| {
        newest.iter().filter(fresh).any(|run| run.settles(alert, *resolved))
    });
    let last = newest.iter().filter(fresh).max_by_key(|run| run.observed_at_s)?;
    settled.then_some(*last)
}

fn envelope(incident: &EvidenceIncident, run: &LinkedRun, now_iso: &str) -> PantheonEnvelope {
    let end = IncidentEnd {
        to_state: "resolved",
        reason: "resolved",
        title: String::from("Resolved: a change worked"),
        summary: format!(
            "Thor carried out {} on {}. Heimdall saw its effect at {}, independently of the executor.",
            run.action_type, run.resource_ref, run.observed_at
        ),
    };
    let mut envelope = incident_transition_envelope(&incident.record, &end, now_iso);
    // One close for each observation, also when other audit entries arrive in between.
    let key = format!("incident:resolved-by-change:{}:{}", incident.record.incident_id, run.run_id);
    envelope.event_id = deterministic_uuid_v4(&key);
    envelope.idempotency_key = key;
    envelope.payload["resolved_by"] = json!("verified_change");
    envelope.payload["evidence_at_s"] = json!(run.observed_at_s);
    envelope.payload["evidence"] = json!({
        "run_id": run.run_id, "execution_id": run.execution_id, "action_type": run.action_type,
        "resource_ref": run.resource_ref, "observation_event_id": run.observation_id,
        "outcome": run.outcome, "health": run.health, "observer": run.observer,
        "observed_at": run.observed_at,
    });
    envelope
}

/// Reads the runs of each open incident from the event log and ends the incidents that are fixed.
/// Nothing depends on the memory of a process, so a restart only delays the close.
pub(super) async fn close_fixed(
    client: &mut PgWireClient,
    open: &[(&EvidenceIncident, Vec<&EvidenceAlert>)],
    now_iso: &str,
) -> Result<Vec<PantheonEnvelope>, String> {
    let mut envelopes = Vec::new();
    for (incident, alerts) in open {
        let runs = read_runs(client, incident, alerts).await?;
        if !runs.iter().any(LinkedRun::is_verified) || waits_for_a_run(client, incident).await? {
            continue;
        }
        let mut settled = Vec::new();
        for alert in alerts {
            settled.push((*alert, finding_is_resolved(client, &alert.finding_id).await?));
        }
        if let Some(run) = proof(&settled, &runs, incident) {
            envelopes.push(envelope(incident, run, now_iso));
        }
    }
    Ok(envelopes)
}

/// The ids under which people and agents name this incident.
fn names(incident: &EvidenceIncident) -> impl Iterator<Item = String> + '_ {
    let record = &incident.record;
    [&record.correlation_id, &record.incident_id, &record.incident_number]
        .into_iter()
        .filter(|name| !name.is_empty())
        .map(|name| pg_quote_literal(name))
}

async fn read_runs(
    client: &mut PgWireClient,
    incident: &EvidenceIncident,
    alerts: &[&EvidenceAlert],
) -> Result<Vec<LinkedRun>, String> {
    let findings = alerts
        .iter()
        .filter(|alert| !alert.finding_id.is_empty())
        .map(|alert| pg_quote_literal(&format!("finding:{}", alert.finding_id)));
    let situations: Vec<String> = names(incident).chain(findings).collect();
    let sql = format!(
        "SELECT run.payload->>'run_id', run.payload->>'state', run.payload->>'mode', \
                run.payload->>'action_type', run.payload->>'resource_ref', \
                run.payload->>'finding_id', run.payload->>'execution_id', \
                run.payload->'drill' = 'true' OR run.payload->'undo'->'untested_rehearsal' = 'true', \
                floor(extract(epoch FROM run.emitted_at))::bigint, \
                (SELECT floor(extract(epoch FROM min(e.emitted_at)))::bigint FROM agent_event e \
                  WHERE e.correlation_id = run.correlation_id AND e.topic = '{run_topic}' \
                    AND e.payload->>'run_id' = run.payload->>'run_id' \
                    AND e.payload->>'state' = 'executed'), \
                seen.event_id, seen.payload->>'outcome', seen.payload->>'health', \
                seen.payload->>'observer', \
                to_char(seen.emitted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                floor(extract(epoch FROM seen.emitted_at))::bigint \
         FROM (SELECT DISTINCT ON (payload->>'run_id') * FROM agent_event \
               WHERE correlation_id IN ({situations}) AND topic = '{run_topic}' \
               ORDER BY payload->>'run_id', seq DESC) run \
         LEFT JOIN agent_event seen ON seen.topic = '{effect_topic}' \
           AND seen.publisher = 'Heimdall' \
           AND seen.idempotency_key = 'effect:' || (run.payload->>'run_id') \
         ORDER BY run.seq DESC LIMIT {MAX_RUNS}",
        run_topic = topic::ACTION_RUN,
        effect_topic = topic::RECOVERY_EFFECT_OBSERVATION,
        situations = situations.join(", "),
    );
    let result =
        client.simple_query(&sql).await.map_err(|_| String::from("incident_runs_read_failed"))?;
    let runs = result.rows.iter().map(|row| {
        let cell = |index: usize| text_cell(row, index);
        LinkedRun {
            run_id: cell(0),
            state: cell(1),
            mode: cell(2),
            action_type: cell(3),
            resource_ref: cell(4),
            finding_id: cell(5),
            execution_id: cell(6),
            is_practice: cell(7) == "t",
            changed_at_s: cell(8).parse().unwrap_or(0),
            executed_at_s: cell(9).parse().ok(),
            observation_id: cell(10),
            outcome: cell(11),
            health: cell(12),
            observer: cell(13),
            observed_at: cell(14),
            observed_at_s: cell(15).parse().ok(),
        }
    });
    Ok(runs.collect())
}

/// Whether a change that somebody asked for on this incident has not become a run yet.
async fn waits_for_a_run(
    client: &mut PgWireClient,
    incident: &EvidenceIncident,
) -> Result<bool, String> {
    let names = names(incident).collect::<Vec<_>>().join(", ");
    let sql = format!(
        "SELECT 1 FROM state_kv park WHERE park.key LIKE 'hil\\_park:%' \
           AND park.value->>'status' = 'pending' AND park.value->>'correlation_id' IN ({names}) \
         UNION ALL SELECT 1 FROM agent_event asked WHERE asked.correlation_id IN ({names}) \
           AND asked.topic = '{approval}' AND asked.payload->>'subject' = 'operator_request' \
           AND asked.payload->>'decision' = 'approved' \
           AND NOT EXISTS (SELECT 1 FROM agent_event run \
             WHERE run.correlation_id = asked.correlation_id AND run.topic = '{run}' \
               AND run.payload->>'approval_id' = asked.payload->>'approval_id') LIMIT 1",
        approval = topic::APPROVAL,
        run = topic::ACTION_RUN,
    );
    let result =
        client.simple_query(&sql).await.map_err(|_| String::from("incident_requests_read_failed"))?;
    Ok(!result.rows.is_empty())
}

async fn finding_is_resolved(client: &mut PgWireClient, finding: &str) -> Result<bool, String> {
    if finding.is_empty() {
        return Ok(false);
    }
    let sql = format!(
        "SELECT 1 FROM ontology_finding WHERE id::text = {} AND state = 'resolved'",
        pg_quote_literal(finding)
    );
    let result =
        client.simple_query(&sql).await.map_err(|_| String::from("incident_finding_read_failed"))?;
    Ok(!result.rows.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn incident() -> EvidenceIncident {
        EvidenceIncident { opened_at_s: 100, changed_at_s: 100, ..EvidenceIncident::default() }
    }

    fn alert(resource: &str) -> EvidenceAlert {
        EvidenceAlert {
            resource_ref: resource.to_string(),
            detected_at: String::from("1970-01-01T00:01:40Z"),
            ..EvidenceAlert::default()
        }
    }

    fn run(resource: &str) -> LinkedRun {
        LinkedRun {
            run_id: format!("run-{resource}"),
            state: String::from("succeeded"),
            mode: String::from("enforce"),
            action_type: String::from("ops.start-vm"),
            resource_ref: resource.to_string(),
            changed_at_s: 300,
            executed_at_s: Some(200),
            observation_id: String::from("event-1"),
            outcome: String::from("verified"),
            health: String::from("healthy"),
            observed_at_s: Some(290),
            ..LinkedRun::default()
        }
    }

    fn ends(alerts: &[EvidenceAlert], runs: &[LinkedRun], incident: &EvidenceIncident) -> bool {
        let alerts: Vec<_> = alerts.iter().map(|alert| (alert, true)).collect();
        proof(&alerts, runs, incident).is_some()
    }

    #[test]
    fn only_a_real_change_with_a_healthy_observed_effect_ends_an_incident() {
        assert!(ends(&[alert("VM-1")], &[run("vm-1")], &incident()));
        assert!(!ends(&[alert("vm-1")], &[], &incident()));
        assert!(!ends(&[], &[run("vm-1")], &incident()));
        type Change = fn(&mut LinkedRun);
        let refused: [(&str, Change); 12] = [
            ("a dry run", |r| r.state = String::from("recorded")),
            ("shadow mode", |r| r.mode = String::from("shadow")),
            ("accepted by Azure only", |r| r.state = String::from("executed")),
            ("no observation", |r| r.observation_id.clear()),
            ("an effect that was not seen", |r| r.outcome = String::from("not_observed")),
            ("an effect that nobody could measure", |r| r.state = String::from("unverified")),
            ("rolled back", |r| r.state = String::from("rolled_back")),
            ("a drill", |r| r.is_practice = true),
            ("a worse resource", |r| r.health = String::from("degraded")),
            ("a health that nobody measured", |r| r.health = String::from("not_affected")),
            ("seen again after the change", |r| r.executed_at_s = Some(99)),
            ("observed before a person set the state", |r| r.observed_at_s = Some(100)),
        ];
        for (why, change) in refused {
            let mut given = run("vm-1");
            change(&mut given);
            assert!(!ends(&[alert("vm-1")], &[given], &incident()), "{why}");
        }
    }

    #[test]
    fn a_change_that_covers_only_a_part_ends_nothing() {
        let both = [alert("vm-1"), alert("vm-2")];
        assert!(!ends(&both, &[run("vm-1")], &incident()), "one resource is not repaired");
        assert!(ends(&both, &[run("vm-1"), run("vm-2")], &incident()));
        let failed = LinkedRun {
            state: String::from("failed"),
            action_type: String::from("ops.scale-out"),
            ..run("vm-1")
        };
        let one = [alert("vm-1")];
        assert!(!ends(&one, &[run("vm-1"), failed.clone()], &incident()), "another change failed");
        let repeated = LinkedRun { action_type: String::from("ops.scale-out"), ..run("vm-1") };
        assert!(ends(&one, &[repeated, failed.clone()], &incident()), "the second attempt worked");
        let before = LinkedRun { changed_at_s: 99, ..failed };
        assert!(ends(&one, &[run("vm-1"), before], &incident()), "from before the incident");
    }

    #[test]
    fn a_promoted_finding_must_itself_be_resolved() {
        let finding = EvidenceAlert { finding_id: String::from("f-1"), ..alert("vm-1") };
        let fix = LinkedRun {
            finding_id: String::from("f-1"),
            health: String::from("not_affected"),
            ..run("vm-1")
        };
        let ends = |resolved: bool, run: &LinkedRun| {
            proof(&[(&finding, resolved)], std::slice::from_ref(run), &incident()).is_some()
        };
        assert!(ends(true, &fix));
        assert!(!ends(false, &fix), "the finding is open again");
        let other = LinkedRun { finding_id: String::new(), ..run("vm-2") };
        assert!(!ends(true, &other), "a change of another resource proves nothing here");
    }
}
