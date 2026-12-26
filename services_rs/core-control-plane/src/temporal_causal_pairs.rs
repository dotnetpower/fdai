//! Which telemetry the causal worker compares, and what the comparison proves.
//!
//! Every pass tests each pair with a known mechanism once and corrects the result for the number of
//! tests, because one of many unrelated pairs always looks related by chance.

use crate::telemetry_concept_map::{canonical_concept_for_metric, normalize_metric_stress};
use fdai_domain_core::causal_ontology::CausalGraph;
use fdai_domain_core::temporal_causal::{
    infer_temporal_causal_verdict, CausalEvidenceGrade, MetricTimeSeries, TelemetryPoint,
    TemporalCausalVerdict,
};
use fdai_http_runtime::pg_adapter::PgWireClient;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const STEP_MS: i64 = 300_000;
const WINDOW_STEPS: i64 = 288;
const MAX_LAG_STEPS: usize = 3;
const MAX_SERIES: usize = 800;
/// Series of recorded changes. They have a limit of their own, because a busy environment records many
/// more kinds of change than it measures values.
const MAX_CHANGES: usize = 10_000;
const MAX_LINKS: usize = 20_000;
const MAX_PAIRS: usize = 1_000;

const CHANGE: &str = "config_change_event";
const TRAFFIC: &str = "traffic_load_surge";
/// What a user of a resource notices.
pub(crate) const SYMPTOMS: [&str; 3] = ["availability_drop", "error_rate_spike", "latency_degradation"];

/// Links whose `from` end needs the `to` end at run time, so trouble of the `to` end reaches it.
const RUNTIME_DEPENDENCIES: &str = "'depends_on', 'kubernetes_backed_by', 'kubernetes_scheduled_on', \
     'routes_to', 'runtime_calls', 'workload_depends_on', 'workload_runs_on'";

/// Changes in one subscription that may show up elsewhere in it.
const SUBSCRIPTION_PAIRS: [(&str, &str); 8] = [
    (CHANGE, "error_rate_spike"),
    (CHANGE, "latency_degradation"),
    (CHANGE, "availability_drop"),
    (TRAFFIC, "cpu_saturation"),
    (TRAFFIC, "cost_anomaly_spike"),
    ("cpu_saturation", "latency_degradation"),
    ("memory_pressure", "error_rate_spike"),
    ("availability_drop", "error_rate_spike"),
];

/// `(subscription, resource)`, both as telemetry names them.
pub(crate) type ResourceKey = (String, String);
/// The series of one resource, one for each concept.
pub(crate) type ResourceSeries = BTreeMap<&'static str, Vec<TelemetryPoint>>;

#[derive(Default)]
pub(crate) struct Telemetry {
    pub(crate) resources: BTreeMap<ResourceKey, ResourceSeries>,
    pub(crate) omitted_series: usize,
}

/// Names one row of `causal_edge_evidence`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct EvidenceKey {
    pub(crate) subscription: String,
    pub(crate) relation: &'static str,
    pub(crate) cause: String,
    pub(crate) effect: String,
}

pub(crate) struct Pair {
    pub(crate) key: EvidenceKey,
    cause: MetricTimeSeries,
    effect: MetricTimeSeries,
    controls: Vec<MetricTimeSeries>,
    pub(crate) graph: CausalGraph,
    /// The resources of cause and effect, unless the pair is about a whole subscription.
    pub(crate) resources: Option<(String, String)>,
}

pub(crate) struct Judged {
    pub(crate) pair: Pair,
    pub(crate) verdict: TemporalCausalVerdict,
}

fn text(row: &[Option<String>], index: usize) -> &str {
    row.get(index).and_then(|cell| cell.as_deref()).unwrap_or("").trim()
}

/// Mean value of every five minutes of the last day, one row for each measured series and each kind of
/// change of a resource.
fn telemetry_sql() -> String {
    format!(
        "SELECT subscription_id, resource_id, metric, steps, total, change::text FROM ( \
           SELECT *, count(*) OVER () AS total, row_number() OVER (PARTITION BY change \
                    ORDER BY samples DESC, subscription_id, resource_id, metric) AS place \
           FROM (SELECT subscription_id, resource_id, metric, \
                        metric ~* '(arm_change_|activity_|drift)' AS change, \
                        string_agg(step || ':' || value, ',' ORDER BY step) AS steps, \
                        count(*) AS samples, min(value) AS low, max(value) AS high \
                 FROM (SELECT subscription_id, resource_id, metric_or_change_concept AS metric, \
                              floor(EXTRACT(EPOCH FROM valid_at) / 300)::bigint AS step, avg(value) AS value \
                       FROM azure_telemetry_series \
                       WHERE valid_at > NOW() - INTERVAL '24 hours' AND valid_at <= NOW() \
                       GROUP BY 1, 2, 3, 4) steps \
                 GROUP BY 1, 2, 3) series \
           WHERE change OR low <> high) ranked \
         WHERE place <= CASE WHEN change THEN {MAX_CHANGES} ELSE {MAX_SERIES} END"
    )
}

pub(crate) async fn read_telemetry(client: &mut PgWireClient, now_ms: i64) -> Result<Telemetry, String> {
    // With the usual memory PostgreSQL sorts a day of telemetry on disk, which takes most of the time
    // that a statement may use.
    client.simple_query("SET work_mem = '64MB'").await?;
    let found = client.simple_query(&telemetry_sql()).await?;
    let total = found.rows.first().and_then(|row| text(row, 4).parse().ok()).unwrap_or(0_usize);
    let mut telemetry = Telemetry { omitted_series: total.saturating_sub(found.rows.len()), ..Telemetry::default() };
    for row in &found.rows {
        let (subscription, resource, metric) = (text(row, 0), text(row, 1), text(row, 2));
        let change = text(row, 5) == "true";
        let concept = if change { CHANGE } else { canonical_concept_for_metric(metric) };
        if subscription.is_empty() || resource.is_empty() || concept == "unclassified_telemetry_signal" {
            continue;
        }
        let points: Vec<TelemetryPoint> = text(row, 3)
            .split(',')
            .filter_map(|cell| {
                let (step, value) = cell.split_once(':')?;
                let value: f64 = value.parse().ok().filter(|value: &f64| value.is_finite())?;
                Some(TelemetryPoint {
                    valid_at_ms: step.parse::<i64>().ok()? * STEP_MS,
                    // The name of a changed thing, such as an availability set, is not a unit.
                    value: if change { value } else { normalize_metric_stress(metric, value) },
                })
            })
            .collect();
        let series = telemetry
            .resources
            .entry((subscription.to_string(), resource.to_string()))
            .or_default()
            .entry(concept)
            .or_default();
        if concept == CHANGE {
            series.extend(points);
        } else if points.len() > series.len() {
            // Several metrics can describe one concept. Use the one that is measured most often.
            *series = points;
        }
    }
    for series in telemetry.resources.values_mut() {
        if let Some(changes) = series.get_mut(CHANGE) {
            *changes = change_presence(changes, now_ms);
        }
    }
    Ok(telemetry)
}

/// 1 in every step with a change and 0 in the others. A change is recorded only when it happens, so
/// a step without a record is a step without a change.
fn change_presence(changes: &[TelemetryPoint], now_ms: i64) -> Vec<TelemetryPoint> {
    let changed: BTreeSet<i64> =
        changes.iter().filter(|p| p.value > 0.0).map(|p| p.valid_at_ms.div_euclid(STEP_MS)).collect();
    let now = now_ms.div_euclid(STEP_MS);
    (now - WINDOW_STEPS + 1..=now)
        .map(|step| TelemetryPoint {
            valid_at_ms: step * STEP_MS,
            value: f64::from(u8::from(changed.contains(&step))),
        })
        .collect()
}

/// `(subscription, dependent, dependency)` of every current run time dependency.
pub(crate) async fn read_dependencies(
    client: &mut PgWireClient,
) -> Result<BTreeSet<(String, String, String)>, String> {
    let found = client
        .simple_query(&format!(
            "SELECT DISTINCT subscription_id, source_ref, target_ref FROM ontology_topology_bitemporal \
             WHERE valid_to IS NULL AND relation_type IN ({RUNTIME_DEPENDENCIES}) \
               AND lower(source_ref) <> lower(target_ref) \
             ORDER BY 1, 2, 3 LIMIT {MAX_LINKS}"
        ))
        .await?;
    Ok(found.rows.iter().map(|row| (text(row, 0).into(), text(row, 1).into(), text(row, 2).into())).collect())
}

pub(crate) fn series(concept: &str, points: &[TelemetryPoint]) -> MetricTimeSeries {
    MetricTimeSeries { concept: concept.to_string(), points: points.to_vec() }
}

fn all_series(resource: &ResourceSeries) -> Vec<MetricTimeSeries> {
    resource.iter().map(|(concept, points)| series(concept, points)).collect()
}

/// Highest value of every step over all resources of a subscription.
fn subscription_series(telemetry: &Telemetry) -> BTreeMap<&str, ResourceSeries> {
    let mut highest: BTreeMap<&str, BTreeMap<&'static str, BTreeMap<i64, f64>>> = BTreeMap::new();
    for ((subscription, _), resource) in &telemetry.resources {
        for (concept, points) in resource {
            let steps = highest.entry(subscription).or_default().entry(concept).or_default();
            for point in points {
                let value = steps.entry(point.valid_at_ms).or_insert(point.value);
                *value = value.max(point.value);
            }
        }
    }
    let points = |steps: BTreeMap<i64, f64>| {
        steps.into_iter().map(|(valid_at_ms, value)| TelemetryPoint { valid_at_ms, value }).collect()
    };
    highest
        .into_iter()
        .map(|(name, concepts)| (name, concepts.into_iter().map(|(c, steps)| (c, points(steps))).collect()))
        .collect()
}

fn short_name(resource: &str) -> String {
    resource.trim_end_matches('/').rsplit('/').next().unwrap_or(resource).trim().to_ascii_lowercase()
}

/// Every pair with a known mechanism, and the number of pairs beyond the limit.
pub(crate) fn pairs(
    telemetry: &Telemetry,
    dependencies: &BTreeSet<(String, String, String)>,
    failures: &CausalGraph,
) -> (Vec<Pair>, usize) {
    let mut found = Vec::new();
    for ((subscription, id), resource) in &telemetry.resources {
        for (cause, cause_points) in resource {
            let reachable = failures.descendants(cause);
            for (effect, effect_points) in resource.iter().filter(|(effect, _)| reachable.contains(**effect)) {
                found.push(Pair {
                    key: EvidenceKey {
                        subscription: subscription.clone(),
                        relation: "temporal_causes",
                        cause: cause.to_string(),
                        effect: effect.to_string(),
                    },
                    cause: series(cause, cause_points),
                    effect: series(effect, effect_points),
                    controls: all_series(resource),
                    graph: failures.clone(),
                    resources: Some((id.clone(), id.clone())),
                });
            }
        }
    }
    for (subscription, concepts) in &subscription_series(telemetry) {
        for (cause, effect) in SUBSCRIPTION_PAIRS {
            let (Some(cause_points), Some(effect_points)) = (concepts.get(cause), concepts.get(effect)) else {
                continue;
            };
            found.push(Pair {
                key: EvidenceKey {
                    subscription: subscription.to_string(),
                    relation: "cross_domain_temporal_causes",
                    cause: cause.to_string(),
                    effect: effect.to_string(),
                },
                cause: series(cause, cause_points),
                effect: series(effect, effect_points),
                controls: all_series(concepts),
                graph: failures.clone(),
                resources: None,
            });
        }
    }
    found.extend(dependency_pairs(telemetry, dependencies, failures));
    let omitted = found.len().saturating_sub(MAX_PAIRS);
    found.truncate(MAX_PAIRS);
    (found, omitted)
}

/// Trouble of a dependency against the symptoms of the resources that need it.
fn dependency_pairs(
    telemetry: &Telemetry,
    dependencies: &BTreeSet<(String, String, String)>,
    failures: &CausalGraph,
) -> Vec<Pair> {
    let folded = |subscription: &str, id: &str| (subscription.to_ascii_lowercase(), id.to_ascii_lowercase());
    let measured: BTreeMap<ResourceKey, (&ResourceKey, &ResourceSeries)> = telemetry
        .resources
        .iter()
        .map(|(key, resource)| (folded(&key.0, &key.1), (key, resource)))
        .collect();
    let mut needs: BTreeMap<ResourceKey, BTreeSet<ResourceKey>> = BTreeMap::new();
    // The evidence names a resource by its last part, so two resources must not share it.
    let mut holders: BTreeMap<ResourceKey, BTreeSet<String>> = BTreeMap::new();
    for (subscription, dependent, dependency) in dependencies {
        needs.entry(folded(subscription, dependent)).or_default().insert(folded(subscription, dependency));
        for id in [dependent, dependency] {
            let (subscription, id) = folded(subscription, id);
            holders.entry((subscription, short_name(&id))).or_default().insert(id);
        }
    }
    let mut found = Vec::new();
    for (dependent_key, dependency_keys) in &needs {
        let Some((dependent, dependent_series)) = measured.get(dependent_key) else { continue };
        for dependency_key in dependency_keys {
            let Some((dependency, dependency_series)) = measured.get(dependency_key) else { continue };
            let names = [&dependency_key.1, &dependent_key.1].map(|id| short_name(id));
            let unique = names.iter().all(|name| {
                holders.get(&(dependent_key.0.clone(), name.clone())).is_some_and(|ids| ids.len() == 1)
            });
            if !unique || names[0] == names[1] {
                continue;
            }
            let shared: Vec<&ResourceKey> = needs
                .get(dependency_key)
                .map(|deeper| dependency_keys.intersection(deeper).collect())
                .unwrap_or_default();
            for (cause, cause_points) in dependency_series.iter().filter(|(cause, _)| **cause != TRAFFIC) {
                let reachable = failures.descendants(cause);
                for effect in SYMPTOMS {
                    let Some(effect_points) = dependent_series.get(effect) else { continue };
                    // A slow or failing dependency can cause any symptom of what calls it.
                    if !SYMPTOMS.contains(cause) && !reachable.contains(effect) {
                        continue;
                    }
                    let (cause_name, effect_name) = (format!("dependency.{cause}"), format!("dependent.{effect}"));
                    let mut graph = CausalGraph::default();
                    graph.add_edge(&cause_name, &effect_name, 0.8, &[]);
                    let mut controls = Vec::new();
                    let mut common = |name: String, points: Option<&Vec<TelemetryPoint>>| {
                        graph.add_edge(&name, &cause_name, 0.8, &[]);
                        graph.add_edge(&name, &effect_name, 0.8, &[]);
                        controls.extend(points.map(|points| series(&name, points)));
                    };
                    // Requests to the dependent resource load both, and so does trouble of a third
                    // resource that both need.
                    common(format!("dependent.{TRAFFIC}"), dependent_series.get(TRAFFIC));
                    for (index, key) in shared.iter().enumerate() {
                        let trouble = measured.get(*key).and_then(|(_, resource)| {
                            SYMPTOMS.iter().chain(["cpu_saturation", "memory_pressure"].iter()).find_map(|c| resource.get(c))
                        });
                        common(format!("shared.{index}"), trouble);
                    }
                    found.push(Pair {
                        key: EvidenceKey {
                            subscription: dependent.0.clone(),
                            relation: "topology_temporal_causes",
                            cause: names[0].clone(),
                            effect: names[1].clone(),
                        },
                        cause: series(&cause_name, cause_points),
                        effect: series(&effect_name, effect_points),
                        controls,
                        graph,
                        resources: Some((dependency.1.clone(), dependent.1.clone())),
                    });
                }
            }
        }
    }
    found
}

fn rank(verdict: &TemporalCausalVerdict) -> u8 {
    match verdict.grade {
        CausalEvidenceGrade::InsufficientEvidence => 0,
        CausalEvidenceGrade::AssociationOnly => 1,
        CausalEvidenceGrade::Confounded => 2,
        _ => 3,
    }
}

/// Tests every pair and keeps the strongest result of each key and its resources, strongest first.
pub(crate) fn judge(pairs: Vec<Pair>, now_ms: i64) -> Vec<Judged> {
    let tests = pairs.len();
    let gain = |v: &TemporalCausalVerdict| v.forward_granger_r2_gain;
    let mut best: BTreeMap<(EvidenceKey, Option<(String, String)>), Judged> = BTreeMap::new();
    for pair in pairs {
        let mut verdict = infer_temporal_causal_verdict(
            &pair.cause, &pair.effect, &pair.controls, &pair.graph, now_ms, STEP_MS, MAX_LAG_STEPS,
        );
        verdict.hold_among(tests);
        // All series measure stress, so a mechanism makes the effect rise with the cause.
        if verdict.grade == CausalEvidenceGrade::TemporalGrangerSupported && verdict.partial_corr_controlled < 0.0 {
            verdict.grade = CausalEvidenceGrade::AssociationOnly;
            verdict.reason_code = String::from("effect_falls_when_cause_rises");
        }
        let place = (pair.key.clone(), pair.resources.clone());
        let stronger = best.get(&place).is_none_or(|known| {
            (rank(&verdict), gain(&verdict)) > (rank(&known.verdict), gain(&known.verdict))
        });
        if stronger {
            best.insert(place, Judged { pair, verdict });
        }
    }
    let mut results: Vec<Judged> = best.into_values().collect();
    results.sort_by(|a, b| {
        rank(&b.verdict).cmp(&rank(&a.verdict)).then(gain(&b.verdict).total_cmp(&gain(&a.verdict)))
    });
    results
}

/// A symptom that began within the last day and has not ended.
pub(crate) struct Symptom<'a> {
    pub(crate) resource: &'a ResourceKey,
    pub(crate) concept: &'static str,
    pub(crate) started_ms: i64,
    rise: f64,
}

/// The largest current rise of a symptom above what is usual for its resource.
pub(crate) fn current_symptom(telemetry: &Telemetry, now_ms: i64) -> Option<Symptom<'_>> {
    let mut largest: Option<Symptom<'_>> = None;
    for (resource, series) in &telemetry.resources {
        for concept in SYMPTOMS {
            let Some(points) = series.get(concept) else { continue };
            let mut usual: Vec<f64> = points.iter().map(|p| p.value).collect();
            usual.sort_by(f64::total_cmp);
            let at = |share: usize| usual.get(usual.len() * share / 100).copied().unwrap_or_default();
            let limit = (at(50) + 3.0 * (at(75) - at(25))).max(at(50) + 0.05);
            let started = points.iter().rev().take_while(|p| p.value > limit).last();
            let latest = points.last().map_or(0, |p| p.valid_at_ms);
            let Some(started) = started.filter(|_| now_ms - latest <= 3 * STEP_MS) else { continue };
            let rise = points.last().map_or(0.0, |p| p.value - at(50));
            if largest.as_ref().is_none_or(|known| rise > known.rise) {
                largest = Some(Symptom { resource, concept, started_ms: started.valid_at_ms, rise });
            }
        }
    }
    largest
}
