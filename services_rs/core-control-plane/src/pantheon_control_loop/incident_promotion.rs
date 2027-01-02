// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Opens an incident from strong evidence alone, or because a person promoted an alert.
//!
//! Only two kinds of evidence are strong enough. The provider confirms that a service or resource
//! is down and nobody asked for it ([`super::power_requests`]), or a security signal by itself proves a compromise. Everything else stays a finding or
//! a suspicious sign that a person can promote in the Console. A sign that stays below the bar
//! still alerts at once.
//!
//! The evidence is an operational alert in `state_kv`. Its `category` says what was observed, so
//! this pass decides from the category and never from the text of an alert. The Console stores the
//! decision of a person on the same alert, so both ways lead to one incident.

use super::canonical_incident_projection::{
    evidence_incident_identity, evidence_source_hash, incident_transition_envelope, IncidentEnd,
    RuleIncident, EVIDENCE_INCIDENT_PREFIX,
};
use super::power_requests::OutageCause;
use super::*;
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;

/// Azure Service Health reports a service issue that is not over.
pub const SERVICE_OUTAGE_KIND: &str = "service_health_outage";
/// Azure Resource Health reports a resource as unavailable, and no customer action caused it.
pub const RESOURCE_OUTAGE_KIND: &str = "resource_health_outage";
/// Microsoft Defender for Cloud raised a security alert of high severity.
pub const DEFENDER_ALERT_KIND: &str = "defender_security_alert";
/// Microsoft Defender for Cloud raised a security alert of lower or unknown severity.
pub const DEFENDER_SIGNAL_KIND: &str = "defender_security_signal";
/// Somebody used a decoy that has no legitimate use.
pub const HONEYTOKEN_KIND: &str = "honeytoken_touched";
/// One actor gained privilege, removed evidence, and read credentials within an hour.
pub const ATTACK_CHAIN_KIND: &str = "attack_stage_chain";

/// Alerts that one pass reads, newest first.
const MAX_ALERTS_PER_PASS: usize = 1_000;
/// Alert IDs that an incident names as its evidence.
const MAX_SOURCE_ALERTS: usize = 50;
/// Incidents that one pass opens. The next pass continues with the rest.
const MAX_OPENED_PER_PASS: usize = 25;

/// The alert category for a Defender security alert with the severity that Defender gave it.
#[must_use]
pub fn defender_alert_kind(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "high" | "critical" | "sev0" | "sev1" => DEFENDER_ALERT_KIND,
        _ => DEFENDER_SIGNAL_KIND,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IncidentClass {
    Service,
    Security,
}

/// One operational alert that may be evidence for an incident.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvidenceAlert {
    pub alert_id: String,
    pub kind: String,
    pub severity: String,
    pub state: String,
    pub title: String,
    pub summary: String,
    pub resource_ref: String,
    pub scope: String,
    pub detected_at: String,
    /// When the condition began, as opposed to when it was last seen.
    pub first_detected_at: String,
    pub acknowledged_at: String,
    /// The finding that the alert reports, when it reports one.
    pub finding_id: String,
    /// The resource has an open security finding of high or critical severity.
    pub on_vulnerable_resource: bool,
    /// A person decided that the alert is an incident.
    pub is_promoted: bool,
    /// `security` or `service`: what the Console recorded for a promoted alert.
    pub promoted_class: String,
    pub promotion_reason: String,
    /// Whether somebody asked for the power change that the outage reports.
    pub outage_cause: OutageCause,
    /// The earlier alert about the same problem whose incident this one belongs to. See [`join_repeats`].
    pub repeats: String,
}

/// The newest incident that a source opened earlier.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvidenceIncident {
    pub record: RuleIncident,
    pub is_closed: bool,
    /// When the incident was opened.
    pub opened_at_s: i64,
    /// When its state changed last, by the agents or by a person.
    pub changed_at_s: i64,
}

impl EvidenceAlert {
    /// The class of an alert that is strong enough without a person.
    fn evidence_class(&self) -> Option<IncidentClass> {
        match self.kind.as_str() {
            SERVICE_OUTAGE_KIND | RESOURCE_OUTAGE_KIND => Some(IncidentClass::Service),
            DEFENDER_ALERT_KIND | HONEYTOKEN_KIND | ATTACK_CHAIN_KIND => Some(IncidentClass::Security),
            DEFENDER_SIGNAL_KIND if self.on_vulnerable_resource => Some(IncidentClass::Security),
            _ => None,
        }
    }

    fn class(&self) -> Option<IncidentClass> {
        self.evidence_class().or_else(|| {
            self.is_promoted.then(|| {
                if self.promoted_class == "security" {
                    IncidentClass::Security
                } else {
                    IncidentClass::Service
                }
            })
        })
    }

    /// Neither Azure nor a security team says when this incident is over, so a change that worked
    /// can end it.
    fn can_end_with_a_change(&self) -> bool {
        self.class() == Some(IncidentClass::Service) && !self.is_provider_outage()
    }

    fn is_provider_outage(&self) -> bool {
        matches!(self.kind.as_str(), SERVICE_OUTAGE_KIND | RESOURCE_OUTAGE_KIND)
    }

    /// Alerts with the same key belong to one incident. Resources that fail together in one
    /// subscription are one outage, not one incident each. Azure can deliver one Defender alert over
    /// several routes, so Defender alerts belong together by the resource under attack.
    fn source_key(&self) -> String {
        match self.kind.as_str() {
            RESOURCE_OUTAGE_KIND => format!("{}|{}", self.kind, self.scope),
            DEFENDER_ALERT_KIND | DEFENDER_SIGNAL_KIND if !self.resource_ref.is_empty() => {
                format!("defender|{}", self.resource_ref.to_ascii_lowercase())
            }
            _ if !self.repeats.is_empty() => format!("alert|{}", self.repeats),
            _ => format!("alert|{}", self.alert_id),
        }
    }

    /// When the evidence for a new incident appeared, or `None` when there is none. An outage counts
    /// from its start, so an incident that a person ended does not come back while it lasts. A
    /// security alert counts from its last sighting, because every sighting is a new act.
    fn evidence_at_s(&self, class: IncidentClass) -> Option<i64> {
        let promoted = self
            .is_promoted
            .then(|| parse_rfc3339_epoch_secs(&self.acknowledged_at))
            .flatten();
        self.sighting_at_s(class).max(promoted)
    }

    fn sighting_at_s(&self, class: IncidentClass) -> Option<i64> {
        self.evidence_class()?;
        let seen = parse_rfc3339_epoch_secs(&self.detected_at)?;
        let began = parse_rfc3339_epoch_secs(&self.first_detected_at).unwrap_or(seen);
        match self.outage_cause {
            OutageCause::Unchecked => {}
            OutageCause::NotAnOutage => return None,
            OutageCause::Outage => return Some(began),
        }
        match (class, self.state.as_str()) {
            (IncidentClass::Service, "open") => Some(began),
            (IncidentClass::Security, "open") => Some(seen),
            // A person judged what was known at that time. A later act is new evidence.
            (IncidentClass::Security, "acknowledged") => {
                parse_rfc3339_epoch_secs(&self.acknowledged_at).filter(|at| seen > *at).map(|_| seen)
            }
            _ => None,
        }
    }

    fn basis(&self) -> &'static str {
        match self.kind.as_str() {
            _ if self.is_promoted => "operator_promotion",
            SERVICE_OUTAGE_KIND => "provider_service_issue",
            RESOURCE_OUTAGE_KIND => "provider_resource_unavailable",
            HONEYTOKEN_KIND => "decoy_used",
            ATTACK_CHAIN_KIND => "attack_stages_by_one_actor",
            DEFENDER_SIGNAL_KIND => "security_alert_on_vulnerable_resource",
            _ => "high_severity_security_alert",
        }
    }
}

/// Days in which the same alert about the same resource still belongs to the incident of the first one.
const SAME_PROBLEM_DAYS: i64 = 7;

/// A problem that comes back is one incident and not a new one each time. Alerts that a person promoted
/// belong together when kind, title and resource are the same and the first was promoted at most
/// [`SAME_PROBLEM_DAYS`] earlier. The order of promotion never changes, so neither does the first.
pub(super) fn join_repeats(alerts: &mut [EvidenceAlert]) {
    let mut order: Vec<(i64, usize)> = alerts.iter().enumerate()
        .filter(|(_, alert)| alert.is_promoted && alert.evidence_class().is_none() && !alert.resource_ref.is_empty())
        .filter_map(|(at, alert)| Some((parse_rfc3339_epoch_secs(&alert.acknowledged_at)?, at)))
        .collect();
    order.sort_by_key(|(promoted, at)| (*promoted, alerts[*at].alert_id.clone()));
    let mut firsts: BTreeMap<(String, String, String), (i64, String)> = BTreeMap::new();
    for (promoted, at) in order {
        let alert = &mut alerts[at];
        let problem = (alert.kind.clone(), alert.title.clone(), alert.resource_ref.to_ascii_lowercase());
        match firsts.get(&problem) {
            Some((first, id)) if promoted - first <= SAME_PROBLEM_DAYS * 86_400 => alert.repeats.clone_from(id),
            _ => { firsts.insert(problem, (promoted, alert.alert_id.clone())); }
        }
    }
}

/// Decides which incidents the alerts open, and which service incidents end because the provider
/// reports recovery. [`super::incident_recovery`] ends the others after a change that worked. A
/// security incident never ends without a person: a quiet attacker is not a removed one.
#[must_use]
pub fn plan_evidence_incidents(
    alerts: &[EvidenceAlert],
    existing: &BTreeMap<String, (usize, EvidenceIncident)>,
    now_iso: &str,
) -> Vec<PantheonEnvelope> {
    let mut groups: BTreeMap<String, Vec<&EvidenceAlert>> = BTreeMap::new();
    for alert in alerts.iter().filter(|alert| alert.class().is_some()) {
        groups.entry(alert.source_key()).or_default().push(alert);
    }
    let mut envelopes = Vec::new();
    let mut opened = 0;
    for (source_key, group) in groups {
        let Some(class) = group[0].class() else { continue };
        let known = existing.get(&evidence_source_hash(&source_key));
        let evidence: Vec<(i64, &EvidenceAlert)> = group
            .iter()
            .filter_map(|alert| alert.evidence_at_s(class).map(|at| (at, *alert)))
            .collect();
        if let Some((_, incident)) = known.filter(|(_, incident)| !incident.is_closed) {
            let recovered =
                group.iter().all(|alert| alert.is_provider_outage() && alert.state == "resolved");
            if recovered {
                let end = IncidentEnd {
                    to_state: "resolved",
                    reason: "resolved",
                    title: String::from("Resolved: the provider reports recovery"),
                    summary: String::from("Azure no longer reports the outage that opened this incident."),
                };
                envelopes.push(incident_transition_envelope(&incident.record, &end, now_iso));
            }
            continue;
        }
        let closed_at = known.map_or(i64::MIN, |(_, incident)| incident.changed_at_s);
        let evidence: Vec<_> = evidence.into_iter().filter(|(at, _)| *at > closed_at).collect();
        let Some((_, lead)) = evidence.iter().min_by_key(|(at, alert)| (*at, &alert.alert_id)) else {
            continue;
        };
        if opened == MAX_OPENED_PER_PASS {
            continue;
        }
        opened += 1;
        let occurrence = known.map_or(1, |(occurrence, _)| occurrence + 1);
        envelopes.push(open_envelope(class, &source_key, occurrence, lead, &evidence, now_iso));
    }
    envelopes
}

fn open_envelope(
    class: IncidentClass,
    source_key: &str,
    occurrence: usize,
    lead: &EvidenceAlert,
    evidence: &[(i64, &EvidenceAlert)],
    now_iso: &str,
) -> PantheonEnvelope {
    let affected: BTreeSet<String> =
        evidence.iter().map(|(_, alert)| alert.resource_ref.to_ascii_lowercase()).collect();
    let source_alert_ids: Vec<&str> =
        evidence.iter().take(MAX_SOURCE_ALERTS).map(|(_, alert)| alert.alert_id.as_str()).collect();
    let (correlation_id, incident_id, incident_number) =
        evidence_incident_identity(source_key, occurrence);
    let (class, vertical) = match class {
        IncidentClass::Service => ("service", "resilience"),
        IncidentClass::Security => ("security", "change_safety"),
    };
    // A stable key: a pass that runs before the audit entry exists must not open it again.
    let key = format!("incident:open:{correlation_id}");
    PantheonEnvelope {
        event_id: deterministic_uuid_v4(&key),
        correlation_id,
        idempotency_key: key,
        topic: String::from(topic::VERDICT),
        publisher: String::from("Forseti"),
        emitted_at: now_iso.to_string(),
        payload: json!({
            "kind": "incident.open",
            "action_kind": "incident.open",
            "actor": "Forseti",
            "producer_principal": "Forseti",
            "incident_id": incident_id,
            "incident_number": incident_number,
            "opened_at": now_iso,
            "state": "open",
            "vertical": vertical,
            "incident_class": class,
            "promotion_basis": lead.basis(),
            "promotion_reason": lead.promotion_reason,
            "source_alert_id": lead.alert_id,
            "source_alert_ids": source_alert_ids,
            "severity": normalize_severity(&lead.severity),
            "title": lead.title,
            "summary": lead.summary,
            "resource_id": lead.resource_ref,
            "target_ref": lead.resource_ref,
            "target_resource_ref": lead.resource_ref,
            "resource_ref": lead.resource_ref,
            "rule_id": format!("fdai.alert.{}", lead.kind),
            "scope_key": lead.scope,
            "subscription": lead.scope,
            "affected_resource_count": affected.len(),
            "evaluator": "fdai.pantheon.incident_promotion",
            "gate_route": "hil",
            "tier": "t0",
            "mode": "shadow",
            "execution_authority": false,
        }),
    }
}

/// Reads the evidence and the incidents that it opened before, and builds the envelopes.
pub(super) async fn promote_evidence(
    client: &mut PgWireClient,
    now_iso: &str,
) -> Result<Vec<PantheonEnvelope>, String> {
    let kinds = [
        SERVICE_OUTAGE_KIND, RESOURCE_OUTAGE_KIND, DEFENDER_ALERT_KIND, DEFENDER_SIGNAL_KIND,
        HONEYTOKEN_KIND, ATTACK_CHAIN_KIND,
    ]
    .map(pg_quote_literal)
    .join(", ");
    let sql = format!(
        "SELECT a.value->>'alert_id', a.value->>'category', a.value->>'severity', \
                COALESCE(a.value->>'state', 'open'), a.value->>'vector', a.value->>'observation', \
                a.value->>'resource_ref', a.value->>'subscription', a.value->>'detected_at', \
                a.value->>'first_detected_at', a.value->>'acknowledged_at', \
                EXISTS (SELECT 1 FROM ontology_finding f WHERE f.state = 'open' \
                  AND lower(f.severity) IN ('critical', 'high') \
                  AND lower(f.resource_ref) = lower(a.value->>'resource_ref') \
                  AND (f.details->>'category' = 'security' \
                       OR jsonb_path_exists(f.details, '$.cve_ids[*]'))), \
                a.value->>'disposition', a.value->>'disposition_class', a.value->>'disposition_reason', \
                substring(a.value->>'evidence_digest' FROM '^finding:(.+)$') \
         FROM state_kv a \
         WHERE a.key LIKE 'runtime:operational-alert:%' \
           AND (a.value->>'category' IN ({kinds}) OR a.value->>'disposition' = 'promoted') \
         ORDER BY a.updated_at DESC LIMIT {MAX_ALERTS_PER_PASS}"
    );
    let result = client
        .simple_query(&sql)
        .await
        .map_err(|_| String::from("incident_evidence_read_failed"))?;
    let mut alerts: Vec<EvidenceAlert> = result
        .rows
        .iter()
        .map(|row| {
            let cell = |index: usize| text_cell(row, index);
            EvidenceAlert {
                alert_id: cell(0),
                kind: cell(1),
                severity: cell(2),
                state: cell(3),
                title: cell(4),
                summary: cell(5),
                resource_ref: cell(6),
                scope: cell(7),
                detected_at: cell(8),
                first_detected_at: cell(9),
                acknowledged_at: cell(10),
                on_vulnerable_resource: cell(11) == "t",
                is_promoted: cell(12) == "promoted",
                promoted_class: cell(13),
                promotion_reason: cell(14),
                finding_id: cell(15),
                outage_cause: OutageCause::Unchecked,
                repeats: String::new(),
            }
        })
        .filter(|alert| !alert.alert_id.is_empty() && alert.class().is_some())
        .collect();
    if alerts.is_empty() {
        return Ok(Vec::new());
    }
    join_repeats(&mut alerts);
    power_requests::check_outages(client, &mut alerts, now_iso).await;
    let sources: BTreeSet<String> =
        alerts.iter().map(|alert| evidence_source_hash(&alert.source_key())).collect();
    let existing = read_evidence_incidents(client, &sources).await?;
    let mut envelopes = plan_evidence_incidents(&alerts, &existing, now_iso);
    let open: Vec<(&EvidenceIncident, Vec<&EvidenceAlert>)> = existing
        .iter()
        .filter(|(_, (_, incident))| !incident.is_closed)
        .map(|(source, (_, incident))| {
            let belongs = |alert: &&EvidenceAlert| evidence_source_hash(&alert.source_key()) == *source;
            (incident, alerts.iter().filter(belongs).collect::<Vec<_>>())
        })
        .filter(|(_, alerts)| alerts.iter().all(|alert| alert.can_end_with_a_change()))
        .collect();
    envelopes.extend(incident_recovery::close_fixed(client, &open, now_iso).await?);
    Ok(envelopes)
}

pub(super) fn text_cell(row: &[Option<String>], index: usize) -> String {
    row.get(index).and_then(|v| v.as_deref()).unwrap_or("").trim().to_string()
}

/// The newest incident of each source, in the state that an operator sees.
async fn read_evidence_incidents(
    client: &mut PgWireClient,
    sources: &BTreeSet<String>,
) -> Result<BTreeMap<String, (usize, EvidenceIncident)>, String> {
    let patterns = sources
        .iter()
        .map(|source| pg_quote_literal(&format!("{EVIDENCE_INCIDENT_PREFIX}{source}-%")))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT p.correlation_id, COALESCE(iv.status, p.projected_state), \
                COALESCE(p.canonical_incident_id, ''), COALESCE(p.canonical_incident_number, ''), \
                COALESCE(p.history->0->'entry'->>'rule_id', ''), p.last_seq, \
                floor(extract(epoch FROM COALESCE(iv.updated_at, moved.at)))::bigint, \
                floor(extract(epoch FROM moved.at))::bigint \
         FROM operator_incident_projection p \
         CROSS JOIN LATERAL (SELECT max((h->>'created_at')::timestamptz) AS at \
           FROM jsonb_array_elements(p.history) h WHERE h->>'action_kind' LIKE 'incident.%') moved \
         LEFT JOIN LATERAL (SELECT iv.value->>'target_status' AS status, iv.updated_at \
           FROM state_kv iv WHERE iv.key LIKE 'console\\_v1:operations:intervention:%' \
             AND iv.value->>'correlation_id' IN \
               (p.correlation_id, p.canonical_incident_id, p.canonical_incident_number) \
             AND COALESCE(iv.value->>'target_status', '') <> '' \
             AND iv.updated_at >= COALESCE(moved.at, '-infinity') \
           ORDER BY iv.updated_at DESC LIMIT 1) iv ON true \
         WHERE p.valid_to_seq IS NULL AND p.has_canonical_incident \
           AND p.correlation_id LIKE ANY (ARRAY[{patterns}])"
    );
    let result = client
        .simple_query(&sql)
        .await
        .map_err(|_| String::from("canonical_incident_projection_read_failed"))?;
    let mut newest: BTreeMap<String, (usize, EvidenceIncident)> = BTreeMap::new();
    for row in &result.rows {
        let correlation_id = text_cell(row, 0);
        let Some((source, occurrence)) = correlation_id
            .strip_prefix(EVIDENCE_INCIDENT_PREFIX)
            .and_then(|rest| rest.rsplit_once('-'))
            .and_then(|(source, n)| Some((source.to_string(), n.parse::<usize>().ok()?)))
        else {
            continue;
        };
        if newest.get(&source).is_some_and(|(known, _)| *known >= occurrence) {
            continue;
        }
        let state = text_cell(row, 1);
        let incident = EvidenceIncident {
            is_closed: matches!(state.as_str(), "resolved" | "closed"),
            changed_at_s: text_cell(row, 6).parse().unwrap_or(0),
            opened_at_s: text_cell(row, 7).parse().unwrap_or(0),
            record: RuleIncident {
                incident_id: text_cell(row, 2),
                incident_number: text_cell(row, 3),
                rule_id: text_cell(row, 4),
                last_seq: text_cell(row, 5),
                correlation_id,
                state,
                ..RuleIncident::default()
            },
        };
        newest.insert(source, (occurrence, incident));
    }
    Ok(newest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-12-20T12:00:00Z";

    fn alert(id: &str, kind: &str) -> EvidenceAlert {
        EvidenceAlert {
            alert_id: id.to_string(),
            kind: kind.to_string(),
            severity: String::from("critical"),
            state: String::from("open"),
            title: format!("title {id}"),
            resource_ref: format!("scope-a/{id}"),
            scope: String::from("scope-a"),
            detected_at: String::from("2026-12-20T11:00:00Z"),
            ..EvidenceAlert::default()
        }
    }

    fn known(
        alert: &EvidenceAlert,
        is_closed: bool,
        changed_at: &str,
    ) -> BTreeMap<String, (usize, EvidenceIncident)> {
        let source = alert.source_key();
        let (correlation_id, incident_id, _) = evidence_incident_identity(&source, 1);
        let record = RuleIncident { correlation_id, incident_id, ..RuleIncident::default() };
        let changed_at_s = parse_rfc3339_epoch_secs(changed_at).unwrap_or(0);
        BTreeMap::from([(
            evidence_source_hash(&source),
            (1, EvidenceIncident { record, is_closed, opened_at_s: changed_at_s, changed_at_s }),
        )])
    }

    fn plan(alerts: &[EvidenceAlert]) -> Vec<PantheonEnvelope> {
        plan_evidence_incidents(alerts, &BTreeMap::new(), NOW)
    }

    #[test]
    fn only_impact_and_proof_of_a_compromise_open_an_incident() {
        for (kind, class) in [
            (SERVICE_OUTAGE_KIND, "service"),
            (RESOURCE_OUTAGE_KIND, "service"),
            (DEFENDER_ALERT_KIND, "security"),
            (HONEYTOKEN_KIND, "security"),
            (ATTACK_CHAIN_KIND, "security"),
        ] {
            let opened = plan(&[alert("a", kind)]);
            assert_eq!(opened.len(), 1, "{kind}");
            assert_eq!(opened[0].payload["kind"], "incident.open");
            assert_eq!(opened[0].payload["incident_class"], class);
            assert_eq!(opened[0].payload["execution_authority"], Value::Bool(false));
        }
        for kind in [
            "activity_threat_hit", "cloud_security_posture_drift", "forseti_opa_violation",
            "fdai.mon.al-14", "fdai.mon.ex-11", "resource_health_unavailable",
            "service_health_advisory", "metric_stress_critical", DEFENDER_SIGNAL_KIND,
        ] {
            assert!(plan(&[alert("a", kind)]).is_empty(), "{kind} must stay a sign");
        }
    }

    #[test]
    fn a_weaker_security_alert_counts_only_on_a_vulnerable_resource() {
        let on_vulnerable =
            EvidenceAlert { on_vulnerable_resource: true, ..alert("a", DEFENDER_SIGNAL_KIND) };
        let opened = plan(&[on_vulnerable]);
        assert_eq!(opened[0].payload["promotion_basis"], "security_alert_on_vulnerable_resource");
        assert_eq!(defender_alert_kind("High"), DEFENDER_ALERT_KIND);
        assert_eq!(defender_alert_kind("Medium"), DEFENDER_SIGNAL_KIND);
        assert_eq!(defender_alert_kind(""), DEFENDER_SIGNAL_KIND);
    }

    #[test]
    fn resources_that_fail_together_are_one_incident() {
        let opened = plan(&[alert("a", RESOURCE_OUTAGE_KIND), alert("b", RESOURCE_OUTAGE_KIND)]);
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].payload["affected_resource_count"], 2);
        assert_eq!(plan(&[alert("a", HONEYTOKEN_KIND), alert("b", HONEYTOKEN_KIND)]).len(), 2);
    }

    #[test]
    fn an_open_incident_is_not_opened_again_and_ends_when_the_provider_reports_recovery() {
        let mut outage = alert("a", SERVICE_OUTAGE_KIND);
        let open = known(&outage, false, "2026-12-20T11:05:00Z");
        assert!(plan_evidence_incidents(&[outage.clone()], &open, NOW).is_empty());

        outage.state = String::from("resolved");
        let ended = plan_evidence_incidents(&[outage], &open, NOW);
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].payload["to_state"], "resolved");

        let mut intrusion = alert("b", HONEYTOKEN_KIND);
        let open = known(&intrusion, false, "2026-12-20T11:05:00Z");
        intrusion.state = String::from("resolved");
        assert!(plan_evidence_incidents(&[intrusion], &open, NOW).is_empty());
    }

    #[test]
    fn a_closed_incident_comes_back_only_for_evidence_after_it() {
        // The outage lasts, and a person has ended the incident.
        let outage = EvidenceAlert {
            first_detected_at: String::from("2026-12-20T09:00:00Z"),
            ..alert("a", SERVICE_OUTAGE_KIND)
        };
        let closed = known(&outage, true, "2026-12-20T10:00:00Z");
        assert!(plan_evidence_incidents(&[outage], &closed, NOW).is_empty());

        let touched = alert("b", HONEYTOKEN_KIND);
        let before = known(&touched, true, "2026-12-20T11:30:00Z");
        assert!(plan_evidence_incidents(&[touched.clone()], &before, NOW).is_empty());
        let after = known(&touched, true, "2026-12-20T10:30:00Z");
        let again = plan_evidence_incidents(&[touched], &after, NOW);
        assert_eq!(again.len(), 1);
        assert!(again[0].correlation_id.ends_with("-2"));
    }

    #[test]
    fn a_reviewed_alert_counts_again_only_after_a_later_act() {
        let mut reviewed = alert("a", ATTACK_CHAIN_KIND);
        reviewed.state = String::from("acknowledged");
        assert!(plan(&[reviewed.clone()]).is_empty(), "unknown review time must not promote");
        reviewed.acknowledged_at = String::from("2026-12-20T11:30:00Z");
        assert!(plan(&[reviewed.clone()]).is_empty());
        reviewed.acknowledged_at = String::from("2026-12-20T10:30:00Z");
        assert_eq!(plan(&[reviewed]).len(), 1);

        let mut outage = alert("b", SERVICE_OUTAGE_KIND);
        outage.state = String::from("acknowledged");
        outage.acknowledged_at = String::from("2026-12-20T10:30:00Z");
        assert!(plan(&[outage]).is_empty());
    }

    #[test]
    fn a_promoted_sign_opens_one_incident_in_any_state_and_stays_closed() {
        let promoted = |id: &str, kind: &str, class: &str| EvidenceAlert {
            state: String::from("acknowledged"),
            acknowledged_at: String::from("2026-12-20T11:30:00Z"),
            is_promoted: true,
            promoted_class: class.to_string(),
            promotion_reason: String::from("not planned"),
            ..alert(id, kind)
        };
        let sign = promoted("a", "fdai.mon.al-14", "security");
        let opened = plan(&[sign.clone()]);
        assert_eq!(opened[0].payload["incident_class"], "security");
        assert_eq!(opened[0].payload["promotion_basis"], "operator_promotion");
        assert_eq!(opened[0].payload["promotion_reason"], "not planned");
        assert_eq!(
            plan(&[promoted("b", "metric_stress_critical", "service")])[0].payload["incident_class"],
            "service"
        );

        // The condition can end before the pass runs. The person still decided.
        let ended = EvidenceAlert { state: String::from("resolved"), ..sign.clone() };
        assert_eq!(plan(&[ended.clone()]).len(), 1);
        let open = known(&ended, false, "2026-12-20T11:31:00Z");
        assert!(plan_evidence_incidents(&[ended], &open, NOW).is_empty(), "only a person ends it");
        let seen_again =
            EvidenceAlert { detected_at: String::from("2026-12-20T11:59:00Z"), ..sign.clone() };
        let closed = known(&sign, true, "2026-12-20T11:40:00Z");
        assert!(plan_evidence_incidents(&[seen_again], &closed, NOW).is_empty());

        // Evidence opened the incident before the person pressed the button.
        let outage = promoted("c", SERVICE_OUTAGE_KIND, "service");
        let open = known(&outage, false, "2026-12-20T11:05:00Z");
        assert!(plan_evidence_incidents(&[outage.clone()], &open, NOW).is_empty());
        let closed = known(&outage, true, "2026-12-20T11:10:00Z");
        assert_eq!(plan_evidence_incidents(&[outage], &closed, NOW).len(), 1);
    }

    #[test]
    fn a_promoted_problem_that_comes_back_within_a_week_stays_one_incident() {
        let promoted = |id: &str, resource: &str, at: &str| EvidenceAlert {
            title: String::from("CPU is high"), resource_ref: resource.to_string(), state: String::from("acknowledged"),
            acknowledged_at: at.to_string(), is_promoted: true, ..alert(id, "metric_stress_critical")
        };
        let mut alerts = [
            promoted("third", "scope-a/vm-1", "2026-12-28T11:00:01Z"), promoted("second", "scope-a/VM-1", "2026-12-27T11:00:00Z"),
            promoted("first", "scope-a/vm-1", "2026-12-20T11:00:00Z"), promoted("other", "scope-a/vm-2", "2026-12-20T11:00:00Z"),
        ];
        join_repeats(&mut alerts);
        assert_eq!(alerts.iter().map(|a| a.repeats.as_str()).collect::<Vec<_>>(), ["", "first", "", ""], "the third came after the week");
        let of = |id: &str| alerts.iter().find(|a| a.alert_id == id).unwrap().clone();
        let open = known(&of("first"), false, "2026-12-20T11:01:00Z");
        assert!(plan_evidence_incidents(&[of("first"), of("second")], &open, NOW).is_empty(), "it joins the open incident");
        let closed = known(&of("first"), true, "2026-12-21T11:01:00Z");
        let again = plan_evidence_incidents(&[of("first"), of("second")], &closed, NOW);
        assert_eq!((again.len(), &again[0].payload["source_alert_id"]), (1, &json!("second")), "a closed one comes back under the same source");
        assert!(again[0].correlation_id.ends_with("-2"), "{}", again[0].correlation_id);
    }

    #[test]
    fn one_defender_alert_over_two_routes_is_one_incident() {
        let on = |id: &str, resource: &str| EvidenceAlert {
            resource_ref: resource.to_string(),
            ..alert(id, DEFENDER_ALERT_KIND)
        };
        let opened = plan(&[on("grid", "scope-a/VM-1"), on("monitor", "scope-a/vm-1")]);
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].payload["affected_resource_count"], 1);
        assert_eq!(opened[0].payload["source_alert_ids"], json!(["grid", "monitor"]));
        assert_eq!(plan(&[on("a", "scope-a/vm-1"), on("b", "scope-a/vm-2")]).len(), 2);
    }

    #[test]
    fn the_same_evidence_always_gives_the_same_event() {
        let first = plan(&[alert("a", HONEYTOKEN_KIND)]);
        let later = plan_evidence_incidents(
            &[alert("a", HONEYTOKEN_KIND)], &BTreeMap::new(), "2026-12-20T12:05:00Z",
        );
        assert_eq!(first[0].idempotency_key, later[0].idempotency_key);
        assert_eq!(first[0].event_id, later[0].event_id);
    }
}
