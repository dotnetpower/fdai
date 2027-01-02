// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The agent registry: 15 agents, the topics each one owns, and the topics each one receives.

use serde::{Deserialize, Serialize};

pub mod topic {
    //! One topic for each object type. Only the owner publishes it.
    pub const EVENT: &str = "object.event";
    pub const CHANGE: &str = "object.change";
    pub const ANOMALY: &str = "object.anomaly";
    pub const DRIFT: &str = "object.drift";
    pub const FORECAST: &str = "object.forecast";
    pub const FORECAST_OUTCOME: &str = "object.forecast-outcome";
    pub const RETRIEVAL_VALIDATION: &str = "object.retrieval-validation";
    pub const EVIDENCE_CONFLICT: &str = "object.evidence-conflict";
    pub const RECOVERY_EFFECT_OBSERVATION: &str = "object.recovery-effect-observation";
    pub const AGENT_HEALTH: &str = "object.agent-health";
    pub const VERDICT: &str = "object.verdict";
    pub const SECURITY_EVENT: &str = "object.security-event";
    pub const ARBITRATION_REQUEST: &str = "object.arbitration-request";
    pub const PROSPECTIVE_LINEAGE: &str = "object.prospective-lineage";
    pub const ARBITRATION_DECISION: &str = "object.arbitration-decision";
    pub const PORTFOLIO_REVIEW: &str = "object.portfolio-review";
    pub const ACTION_RUN: &str = "object.action-run";
    pub const ROLLBACK: &str = "object.rollback";
    pub const APPROVAL: &str = "object.approval";
    pub const CONVERSATION: &str = "object.conversation";
    pub const TURN: &str = "object.turn";
    pub const HANDOFF_ESCALATION: &str = "object.handoff-escalation";
    pub const POST_TURN_REVIEW: &str = "object.post-turn-review";
    pub const AUDIT_ENTRY: &str = "object.audit-entry";
    pub const ISSUE: &str = "object.issue";
    pub const RULE: &str = "object.rule";
    pub const POLICY: &str = "object.policy";
    pub const POLICY_ACTIVATION_REQUEST: &str = "object.policy-activation-request";
    pub const RULE_GENERATION_BUILD_REQUEST: &str = "object.rule-generation-build-request";
    pub const RULE_GENERATION_BUILD_RESULT: &str = "object.rule-generation-build-result";
    pub const STATE_SNAPSHOT: &str = "object.state-snapshot";
    pub const CONTEXT_INDEX: &str = "object.context-index";
    pub const RULE_CANDIDATE: &str = "object.rule-candidate";
    pub const PATTERN: &str = "object.pattern";
    pub const COST_ANOMALY: &str = "object.cost-anomaly";
    pub const CAPACITY_FORECAST: &str = "object.capacity-forecast";
    pub const CAPACITY_GRADUATION: &str = "object.capacity-graduation-recommendation";
    pub const CHAOS_EXPERIMENT: &str = "object.chaos-experiment";
    pub const RESILIENCE_SCORE: &str = "object.resilience-score";
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AgentName {
    Odin,
    Thor,
    Forseti,
    Huginn,
    Heimdall,
    Vidar,
    Var,
    Bragi,
    Saga,
    Mimir,
    Muninn,
    Norns,
    Njord,
    Freyr,
    Loki,
}

impl AgentName {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Odin => "Odin",
            Self::Thor => "Thor",
            Self::Forseti => "Forseti",
            Self::Huginn => "Huginn",
            Self::Heimdall => "Heimdall",
            Self::Vidar => "Vidar",
            Self::Var => "Var",
            Self::Bragi => "Bragi",
            Self::Saga => "Saga",
            Self::Mimir => "Mimir",
            Self::Muninn => "Muninn",
            Self::Norns => "Norns",
            Self::Njord => "Njord",
            Self::Freyr => "Freyr",
            Self::Loki => "Loki",
        }
    }

    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        SPECS.iter().map(|spec| spec.name).find(|agent| agent.as_str() == name)
    }
}

impl std::fmt::Display for AgentName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    Governance,
    Pipeline,
    Domain,
}

#[derive(Clone, Copy, Debug)]
pub struct AgentSpec {
    pub name: AgentName,
    pub layer: Layer,
    pub role: &'static str,
    /// Topics that only this agent publishes.
    pub owns: &'static [&'static str],
    pub subscribes: &'static [&'static str],
    /// Without this agent, no new change to a customer resource may start.
    pub mutation_dependency: bool,
    /// A failed event blocks later events for the same resource until an operator redrives it.
    pub stops_on_failure: bool,
}

const fn spec(
    name: AgentName,
    layer: Layer,
    role: &'static str,
    owns: &'static [&'static str],
    subscribes: &'static [&'static str],
) -> AgentSpec {
    AgentSpec { name, layer, role, owns, subscribes, mutation_dependency: false, stops_on_failure: false }
}

const fn critical(mut spec: AgentSpec, stops_on_failure: bool) -> AgentSpec {
    spec.mutation_dependency = true;
    spec.stops_on_failure = stops_on_failure;
    spec
}

/// The complete registry. The pantheon has exactly these 15 agents.
pub const SPECS: &[AgentSpec] = &[
    spec(
        AgentName::Odin,
        Layer::Governance,
        "Arbitrates between competing domain goals and reviews the week",
        &[topic::ARBITRATION_DECISION, topic::PORTFOLIO_REVIEW],
        &[topic::ARBITRATION_REQUEST, topic::VERDICT, topic::AGENT_HEALTH],
    ),
    critical(
        spec(
            AgentName::Thor,
            Layer::Pipeline,
            "The only agent that starts a change, through the isolated executor",
            &[topic::ACTION_RUN],
            &[topic::VERDICT, topic::APPROVAL, topic::ROLLBACK, topic::RECOVERY_EFFECT_OBSERVATION],
        ),
        true,
    ),
    critical(
        spec(
            AgentName::Forseti,
            Layer::Pipeline,
            "Judges signals against policy and never executes",
            &[
                topic::VERDICT,
                topic::SECURITY_EVENT,
                topic::ARBITRATION_REQUEST,
                topic::PROSPECTIVE_LINEAGE,
            ],
            &[
                topic::CHANGE,
                topic::EVENT,
                topic::CONTEXT_INDEX,
                topic::ROLLBACK,
                topic::ANOMALY,
                topic::DRIFT,
                topic::FORECAST,
                topic::RESILIENCE_SCORE,
                topic::CHAOS_EXPERIMENT,
                topic::COST_ANOMALY,
                topic::CAPACITY_FORECAST,
                topic::CAPACITY_GRADUATION,
                topic::ARBITRATION_DECISION,
                topic::EVIDENCE_CONFLICT,
                topic::RULE,
            ],
        ),
        false,
    ),
    spec(
        AgentName::Huginn,
        Layer::Pipeline,
        "Receives outside signals, normalizes them, and removes duplicates",
        &[topic::EVENT, topic::CHANGE],
        &[],
    ),
    critical(
        spec(
            AgentName::Heimdall,
            Layer::Pipeline,
            "Detects anomalies and changed settings, and independently verifies effects",
            &[
                topic::ANOMALY,
                topic::DRIFT,
                topic::FORECAST,
                topic::FORECAST_OUTCOME,
                topic::RETRIEVAL_VALIDATION,
                topic::EVIDENCE_CONFLICT,
                topic::RECOVERY_EFFECT_OBSERVATION,
                topic::AGENT_HEALTH,
            ],
            &[
                topic::EVENT,
                topic::CHANGE,
                topic::ACTION_RUN,
                topic::SECURITY_EVENT,
                topic::RULE_GENERATION_BUILD_RESULT,
            ],
        ),
        false,
    ),
    critical(
        spec(
            AgentName::Vidar,
            Layer::Pipeline,
            "Prepares and requests the rollback of a failed change",
            &[topic::ROLLBACK],
            &[topic::ACTION_RUN],
        ),
        true,
    ),
    spec(
        AgentName::Var,
        Layer::Pipeline,
        "Collects human approvals and enforces separation and quorum",
        &[topic::APPROVAL],
        &[topic::ACTION_RUN, topic::POLICY_ACTIVATION_REQUEST],
    ),
    spec(
        AgentName::Bragi,
        Layer::Pipeline,
        "Talks with operators and reports progress",
        &[
            topic::CONVERSATION,
            topic::TURN,
            topic::HANDOFF_ESCALATION,
            topic::POST_TURN_REVIEW,
        ],
        &[topic::VERDICT, topic::AGENT_HEALTH, topic::ISSUE, topic::RULE, topic::PORTFOLIO_REVIEW],
    ),
    critical(
        spec(
            AgentName::Saga,
            Layer::Governance,
            "Writes the tamper-evident audit chain",
            &[topic::AUDIT_ENTRY, topic::ISSUE],
            &[
                topic::EVENT,
                topic::ANOMALY,
                topic::DRIFT,
                topic::FORECAST,
                topic::FORECAST_OUTCOME,
                topic::RETRIEVAL_VALIDATION,
                topic::EVIDENCE_CONFLICT,
                topic::RECOVERY_EFFECT_OBSERVATION,
                topic::AGENT_HEALTH,
                topic::VERDICT,
                topic::SECURITY_EVENT,
                topic::ARBITRATION_REQUEST,
                topic::ARBITRATION_DECISION,
                topic::PORTFOLIO_REVIEW,
                topic::PROSPECTIVE_LINEAGE,
                topic::ACTION_RUN,
                topic::ROLLBACK,
                topic::APPROVAL,
                topic::ISSUE,
                topic::HANDOFF_ESCALATION,
                topic::RULE,
                topic::POLICY,
                topic::POLICY_ACTIVATION_REQUEST,
                topic::RULE_CANDIDATE,
                topic::PATTERN,
                topic::STATE_SNAPSHOT,
                topic::CONTEXT_INDEX,
                topic::COST_ANOMALY,
                topic::CAPACITY_FORECAST,
                topic::CAPACITY_GRADUATION,
                topic::CHAOS_EXPERIMENT,
                topic::RESILIENCE_SCORE,
            ],
        ),
        true,
    ),
    spec(
        AgentName::Mimir,
        Layer::Governance,
        "Reviews rule candidates and stewards the rule catalog",
        &[
            topic::RULE,
            topic::POLICY,
            topic::POLICY_ACTIVATION_REQUEST,
            topic::RULE_GENERATION_BUILD_REQUEST,
            topic::RULE_GENERATION_BUILD_RESULT,
        ],
        &[
            topic::RULE_CANDIDATE,
            topic::ISSUE,
            topic::RULE_GENERATION_BUILD_REQUEST,
            topic::RETRIEVAL_VALIDATION,
            topic::APPROVAL,
            topic::ACTION_RUN,
        ],
    ),
    spec(
        AgentName::Muninn,
        Layer::Governance,
        "Keeps state snapshots and the history of closed cases",
        &[topic::STATE_SNAPSHOT, topic::CONTEXT_INDEX],
        &[
            topic::CONVERSATION,
            topic::TURN,
            topic::AUDIT_ENTRY,
        ],
    ),
    spec(
        AgentName::Norns,
        Layer::Governance,
        "Learns from outcomes and proposes rule changes, never applies them",
        &[topic::RULE_CANDIDATE, topic::PATTERN],
        &[
            topic::AUDIT_ENTRY,
            topic::APPROVAL,
            topic::POST_TURN_REVIEW,
            topic::CONTEXT_INDEX,
            topic::FORECAST_OUTCOME,
        ],
    ),
    spec(
        AgentName::Njord,
        Layer::Domain,
        "Detects unusual cost and watches the monthly budgets",
        &[topic::COST_ANOMALY],
        &[topic::EVENT],
    ),
    spec(
        AgentName::Freyr,
        Layer::Domain,
        "Forecasts capacity needs",
        &[topic::CAPACITY_FORECAST, topic::CAPACITY_GRADUATION],
        &[topic::EVENT, topic::COST_ANOMALY],
    ),
    spec(
        AgentName::Loki,
        Layer::Domain,
        "Scores resilience and proposes experiments that a person must approve",
        &[topic::CHAOS_EXPERIMENT, topic::RESILIENCE_SCORE],
        &[topic::EVENT, topic::ACTION_RUN],
    ),
];

#[must_use]
pub fn spec_of(agent: AgentName) -> &'static AgentSpec {
    SPECS.iter().find(|spec| spec.name == agent).unwrap_or(&SPECS[0])
}

/// The only agent that may publish `topic`. An unknown topic has no owner and is refused.
#[must_use]
pub fn owner_of(topic: &str) -> Option<AgentName> {
    SPECS.iter().find(|spec| spec.owns.contains(&topic)).map(|spec| spec.name)
}

pub fn subscribers_of(topic: &str) -> impl Iterator<Item = AgentName> + '_ {
    SPECS.iter().filter(move |spec| spec.subscribes.contains(&topic)).map(|spec| spec.name)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn there_are_exactly_fifteen_agents_and_each_name_parses() {
        let names: BTreeSet<_> = SPECS.iter().map(|spec| spec.name).collect();
        assert_eq!(names.len(), 15);
        for name in names {
            assert_eq!(AgentName::parse(name.as_str()), Some(name));
            assert_eq!(spec_of(name).name, name);
        }
        assert_eq!(AgentName::parse("Tyr"), None);
    }

    #[test]
    fn every_topic_has_one_owner_and_someone_who_acts_on_it() {
        let mut owners: BTreeMap<&str, usize> = BTreeMap::new();
        for topic in SPECS.iter().flat_map(|spec| spec.owns) {
            *owners.entry(topic).or_default() += 1;
        }
        assert!(owners.values().all(|count| *count == 1), "{owners:?}");
        for topic in owners.keys() {
            assert!(subscribers_of(topic).next().is_some(), "{topic} has no subscriber");
        }
        for spec in SPECS {
            for topic in spec.subscribes {
                assert!(owners.contains_key(topic), "{} receives unowned {topic}", spec.name);
            }
        }
    }

    #[test]
    fn saga_audits_every_decision_and_action() {
        // Raw changes and conversation content are high volume or personal. Their consumers
        // publish the decisions that Saga audits.
        let not_audited = [
            topic::CHANGE,
            topic::AUDIT_ENTRY,
            topic::CONVERSATION,
            topic::TURN,
            topic::POST_TURN_REVIEW,
            topic::RULE_GENERATION_BUILD_REQUEST,
            topic::RULE_GENERATION_BUILD_RESULT,
        ];
        let saga = spec_of(AgentName::Saga);
        for topic in SPECS.iter().flat_map(|spec| spec.owns) {
            assert_ne!(saga.subscribes.contains(topic), not_audited.contains(topic), "{topic}");
        }
    }
}
