// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Detects one actor who gains access, removes evidence, and reads credentials in a short time.
//!
//! Each of these acts is ordinary on its own, and a deployment often combines two of them. The
//! three together from one identity are strong evidence of a compromise, so this result, unlike a
//! single suspicious act, may open a security incident without a person.

use std::collections::BTreeMap;

use super::activity_log_rules::is_failed_status;
use super::{contains_ci, MandatoryArmEvent, MandatoryMonitoringPolicy};

/// Longest time between the first and the last act of a chain.
pub const ATTACK_CHAIN_WINDOW_MS: i64 = 60 * 60 * 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttackStage {
    PrivilegeGain,
    EvidenceRemoval,
    CredentialRead,
}

impl AttackStage {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PrivilegeGain => "privilege_gain",
            Self::EvidenceRemoval => "evidence_removal",
            Self::CredentialRead => "credential_read",
        }
    }
}

/// The acts of one actor that together cover every [`AttackStage`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackStageChain {
    pub actor: String,
    pub subscription_id: String,
    /// The act that completed the chain.
    pub completed_at_ms: i64,
    pub completed_on: String,
    /// The newest act of this actor that belongs to it.
    pub last_act_ms: i64,
    /// The first act of each stage, in time order.
    pub steps: Vec<(AttackStage, MandatoryArmEvent)>,
}

/// The stage that an ARM operation belongs to. Conditional writes stay out, because the operation
/// name alone does not prove that they weakened anything.
#[must_use]
pub fn attack_stage_of(operation: &str) -> Option<AttackStage> {
    let op = operation.trim().to_ascii_lowercase();
    const PRIVILEGE: &[&str] = &[
        "microsoft.authorization/roleassignments/write",
        "microsoft.authorization/roledefinitions/write",
        "microsoft.authorization/elevateaccess/action",
        "microsoft.managedidentity/userassignedidentities/federatedidentitycredentials/write",
        "microsoft.managedservices/registrationassignments/write",
    ];
    // Diagnostic settings are nested below the resource that they watch.
    const EVIDENCE: &[&str] = &[
        "microsoft.insights/diagnosticsettings/delete",
        "microsoft.insights/datacollectionrules/delete",
        "microsoft.insights/activitylogalerts/delete",
        "microsoft.operationalinsights/workspaces/delete",
        "microsoft.operationalinsights/workspaces/purge/action",
    ];
    let is = |names: &[&str]| {
        names.iter().any(|name| {
            op.strip_suffix(name).is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
        })
    };
    if is(PRIVILEGE) {
        Some(AttackStage::PrivilegeGain)
    } else if is(EVIDENCE) {
        Some(AttackStage::EvidenceRemoval)
    } else if crate::subscription_security_shield::breach_investigation::operations::is_secret_read(&op)
        || op.ends_with("/listkeys")
        || op.ends_with("/begingetaccess/action")
    {
        Some(AttackStage::CredentialRead)
    } else {
        None
    }
}

/// Finds the latest complete chain of each actor. What the same actor did more than an hour apart is looked
/// at on its own, because the past can be read after the present. Failed acts and approved automation do
/// not count.
#[must_use]
pub fn find_attack_stage_chains(
    events: &[MandatoryArmEvent],
    policy: &MandatoryMonitoringPolicy,
) -> Vec<AttackStageChain> {
    let mut by_actor: BTreeMap<String, Vec<(AttackStage, &MandatoryArmEvent)>> = BTreeMap::new();
    for event in events {
        let caller = event.caller.trim();
        // A redacted caller stands for many people, so their acts cannot be joined.
        if caller.is_empty()
            || caller.contains("[REDACTED")
            || is_failed_status(&event.status)
            || contains_ci(&policy.cicd_principals, caller)
            || contains_ci(&policy.cicd_principals, &event.caller_object_id)
        {
            continue;
        }
        if let Some(stage) = attack_stage_of(&event.operation) {
            by_actor.entry(caller.to_ascii_lowercase()).or_default().push((stage, event));
        }
    }
    let mut chains = Vec::new();
    for mut acts in by_actor.into_values() {
        acts.sort_by_key(|(_, event)| event.timestamp_ms);
        let parts = acts.chunk_by(|(_, a), (_, b)| b.timestamp_ms.saturating_sub(a.timestamp_ms) <= ATTACK_CHAIN_WINDOW_MS);
        chains.extend(parts.filter_map(latest_chain));
    }
    chains
}

/// The latest chain in the acts of one actor, which are in time order.
fn latest_chain(acts: &[(AttackStage, &MandatoryArmEvent)]) -> Option<AttackStageChain> {
    let last_act_ms = acts.last()?.1.timestamp_ms;
    acts.iter().enumerate().rev().find_map(|(index, (_, last))| {
        let start = last.timestamp_ms.saturating_sub(ATTACK_CHAIN_WINDOW_MS);
        let mut first: BTreeMap<AttackStage, &MandatoryArmEvent> = BTreeMap::new();
        for (stage, event) in acts[..=index].iter().filter(|(_, event)| event.timestamp_ms >= start) {
            first.entry(*stage).or_insert(event);
        }
        if first.len() < 3 {
            return None;
        }
        let mut steps: Vec<_> = first.into_iter().map(|(stage, event)| (stage, event.clone())).collect();
        steps.sort_by_key(|(_, event)| event.timestamp_ms);
        // The chain is complete at the last of the first acts; later repeats do not renew it.
        let done = steps.last()?.1.clone();
        Some(AttackStageChain {
            actor: done.caller.trim().to_string(),
            subscription_id: done.subscription_id.trim().to_string(),
            completed_at_ms: done.timestamp_ms,
            completed_on: done.resource_id.trim().to_string(),
            last_act_ms,
            steps,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60_000;
    const GRANT: &str = "Microsoft.Authorization/roleAssignments/write";
    const WIPE: &str = "Microsoft.Insights/diagnosticSettings/delete";
    const KEYS: &str = "Microsoft.Storage/storageAccounts/listKeys/action";

    fn act(minute: i64, caller: &str, operation: &str) -> MandatoryArmEvent {
        MandatoryArmEvent {
            timestamp_ms: minute * MINUTE,
            subscription_id: String::from("sub-a"),
            caller: caller.to_string(),
            operation: operation.to_string(),
            resource_id: format!("resource-{minute}"),
            status: String::from("Succeeded"),
            ..MandatoryArmEvent::default()
        }
    }

    fn find(events: &[MandatoryArmEvent]) -> Vec<AttackStageChain> {
        find_attack_stage_chains(events, &MandatoryMonitoringPolicy::default())
    }

    #[test]
    fn one_actor_who_covers_every_stage_within_an_hour_is_a_chain() {
        let chains = find(&[act(0, "Actor-A", GRANT), act(20, "actor-a", WIPE), act(50, "actor-a", KEYS)]);
        assert_eq!(chains.len(), 1);
        assert_eq!(chains[0].completed_at_ms, 50 * MINUTE);
        assert_eq!(chains[0].completed_on, "resource-50");
        assert_eq!(
            chains[0].steps.iter().map(|(stage, _)| *stage).collect::<Vec<_>>(),
            [AttackStage::PrivilegeGain, AttackStage::EvidenceRemoval, AttackStage::CredentialRead]
        );
    }

    #[test]
    fn repeats_missing_stages_other_actors_and_slow_acts_are_not_a_chain() {
        let repeated: Vec<_> = (0..20).map(|minute| act(minute, "actor-a", KEYS)).collect();
        assert!(find(&repeated).is_empty());
        // What a deployment does: grant a role, read a key, and run a command.
        let deployment = [
            act(0, "actor-a", GRANT),
            act(1, "actor-a", KEYS),
            act(2, "actor-a", "Microsoft.Compute/virtualMachines/runCommand/action"),
        ];
        assert!(find(&deployment).is_empty());
        assert!(find(&[act(0, "actor-a", GRANT), act(1, "actor-b", WIPE), act(2, "actor-a", KEYS)]).is_empty());
        assert!(find(&[act(0, "actor-a", GRANT), act(30, "actor-a", WIPE), act(61, "actor-a", KEYS)]).is_empty());
    }

    #[test]
    fn failed_acts_approved_automation_and_redacted_callers_do_not_count() {
        let mut denied = [act(0, "actor-a", GRANT), act(1, "actor-a", WIPE), act(2, "actor-a", KEYS)];
        let chain = denied.clone();
        denied[1].status = String::from("Failed");
        assert!(find(&denied).is_empty());

        let policy = MandatoryMonitoringPolicy {
            cicd_principals: vec![String::from("ACTOR-A")],
            ..MandatoryMonitoringPolicy::default()
        };
        assert!(find_attack_stage_chains(&chain, &policy).is_empty());

        let redacted = chain.map(|event| MandatoryArmEvent {
            caller: String::from("[REDACTED:EMAIL]"),
            ..event
        });
        assert!(find(&redacted).is_empty());
    }

    #[test]
    fn a_repeat_after_the_chain_keeps_its_completion_time() {
        let mut events = vec![act(0, "actor-a", GRANT), act(5, "actor-a", WIPE), act(10, "actor-a", KEYS)];
        let first = find(&events);
        events.push(act(15, "actor-a", KEYS));
        let later = find(&events);
        assert_eq!((later.len(), later[0].completed_at_ms, &later[0].steps), (1, first[0].completed_at_ms, &first[0].steps));
        assert_eq!(later[0].last_act_ms, 15 * MINUTE);
    }

    #[test]
    fn a_chain_of_another_day_is_found_next_to_the_latest_one() {
        let day = 24 * 60;
        let events: Vec<_> = [0, day]
            .iter()
            .flat_map(|d| [act(*d, "actor-a", GRANT), act(d + 5, "actor-a", WIPE), act(d + 10, "actor-a", KEYS)])
            .collect();
        let done: Vec<i64> = find(&events).iter().map(|c| c.completed_at_ms / MINUTE).collect();
        assert_eq!(done, [10, day + 10]);
    }
}
