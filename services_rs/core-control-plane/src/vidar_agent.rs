// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Vidar Pantheon Agent — Independent Effect Verification, Rollback Rehearsal & DR Control.
//!
//! Hard-dependency Fail-Closed agent:
//! - Never executes original state-mutating actions (`Thor` is sole privileged executor).
//! - Rejects promotion of any `ProofCarryingFindingContract` unless initialized, event-bus and
//!   rollback-rehearsal ports are bound, constitutional `invariants_hold()` pass, traversal
//!   budget is non-truncated (`is_complete()`), independent observation passed, and rollback
//!   rehearsal succeeded.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::vuln_proof_contract::ProofCarryingFindingContract;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vidar {
    pub initialized: bool,
    bound_bus: Option<String>,
    rollback_rehearsal_port: Option<String>,
    typed_read_demoter: Option<String>,
    rollback_contracts: BTreeMap<String, String>,
    validated_contracts: i64,
}

impl Vidar {
    #[must_use]
    pub fn new_initialized() -> Self {
        Self {
            initialized: true,
            ..Self::default()
        }
    }

    pub fn bind_bus(&mut self, bus: String) {
        if !self.initialized || bus.trim().is_empty() {
            return;
        }
        self.bound_bus = Some(bus);
    }

    pub fn bind_rollback_rehearsal_port(&mut self, port: Option<String>) {
        if !self.initialized {
            return;
        }
        self.rollback_rehearsal_port = port.filter(|p| !p.trim().is_empty());
    }

    #[must_use]
    pub fn validated_contract_count(&self) -> i64 {
        self.validated_contracts
    }

    pub async fn maintenance_tick(&self) {
        if !self.initialized {
            return;
        }
    }

    pub fn bind_rollback_contracts(
        &mut self,
        contracts_by_action_type: BTreeMap<String, String>,
    ) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("component_not_initialized");
        }
        if self.bound_bus.is_none() {
            return Err("event_bus_not_bound");
        }
        if contracts_by_action_type.is_empty() {
            return Err("rollback_contracts_empty");
        }
        self.rollback_contracts = contracts_by_action_type;
        self.validate_rollback_paths();
        Ok(())
    }

    pub fn validate_rollback_paths(&mut self) {
        if !self.initialized {
            self.validated_contracts = 0;
            return;
        }
        let validated = self
            .rollback_contracts
            .iter()
            .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
            .count();
        self.validated_contracts = i64::try_from(validated).unwrap_or(i64::MAX);
    }

    pub fn bind_typed_read_demoter(&mut self, demoter: String) {
        if !self.initialized || demoter.trim().is_empty() {
            return;
        }
        self.typed_read_demoter = Some(demoter);
    }

    /// Independent effect verification gate for `ProofCarryingFindingContract`.
    /// Strictly Fail-Closed: any missing binding, broken invariant, truncated traversal,
    /// failed observation, or unrehearsed rollback blocks promotion (`vidar_effect_verified=Some(false)`).
    pub fn verify_finding_effect(
        &mut self,
        contract: &mut ProofCarryingFindingContract,
        independent_observation_passed: bool,
        rollback_rehearsed: bool,
    ) -> Result<bool, &'static str> {
        if !self.initialized {
            contract.vidar_effect_verified = Some(false);
            return Err("vidar_not_initialized");
        }
        if self.bound_bus.is_none() {
            contract.vidar_effect_verified = Some(false);
            return Err("vidar_bus_not_bound");
        }
        if self.rollback_rehearsal_port.is_none() {
            contract.vidar_effect_verified = Some(false);
            return Err("vidar_rollback_rehearsal_port_not_bound");
        }
        if !contract.invariants_hold() {
            contract.vidar_effect_verified = Some(false);
            return Err("constitutional_invariants_violated");
        }
        if !contract.t0_t1_verified {
            contract.vidar_effect_verified = Some(false);
            return Err("deterministic_t0_t1_proof_missing");
        }
        if !contract.budget_receipt.is_complete() {
            contract.vidar_effect_verified = Some(false);
            return Err("fail_closed_truncated_traversal");
        }
        let verified = independent_observation_passed && rollback_rehearsed;
        contract.vidar_effect_verified = Some(verified);
        if verified {
            self.validated_contracts = self.validated_contracts.saturating_add(1);
        }
        Ok(verified)
    }
}

pub const PUBLIC_EXPORTS: &[&str] = &[
    "RollbackClaimInProgressError",
    "RollbackExecutor",
    "RollbackRecord",
    "Vidar",
];

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::vuln_proof_contract::{
        evaluate_traversal_budget, ProofEvidenceGrade, TraversalBudget, VulnerabilityDomain,
    };

    fn sample_contract(truncated: bool) -> ProofCarryingFindingContract {
        let receipt = if truncated {
            evaluate_traversal_budget(TraversalBudget::new(2, 100, 10), 3, 20, 2, 1)
        } else {
            evaluate_traversal_budget(TraversalBudget::default(), 2, 20, 2, 0)
        };
        ProofCarryingFindingContract::new_shadow_verified(
            "VIDAR-001",
            VulnerabilityDomain::CloudFormal,
            "CWE-284",
            "kv-prod",
            "ZELKOVA+TIROS",
            "smt:allow_from_internet",
            None,
            ProofEvidenceGrade::FormalSmtDatalogProof,
            0.96,
            receipt,
        )
    }

    fn bound_vidar() -> Vidar {
        let mut v = Vidar::new_initialized();
        v.bind_bus(String::from("kafka://fdai-events"));
        v.bind_rollback_rehearsal_port(Some(String::from("port://vidar-rehearsal")));
        v
    }

    #[test]
    fn uninitialized_vidar_fails_closed_on_effect_and_contract_binding() {
        let mut v = Vidar::default();
        let mut c = sample_contract(false);
        assert_eq!(
            v.verify_finding_effect(&mut c, true, true),
            Err("vidar_not_initialized")
        );
        assert_eq!(c.vidar_effect_verified, Some(false));
        assert!(!c.eligible_for_promotion());
        assert_eq!(
            v.bind_rollback_contracts(BTreeMap::new()),
            Err("component_not_initialized")
        );
    }

    #[test]
    fn unbound_bus_or_rehearsal_port_blocks_verification() {
        let mut v = Vidar::new_initialized();
        let mut c = sample_contract(false);
        assert_eq!(
            v.verify_finding_effect(&mut c, true, true),
            Err("vidar_bus_not_bound")
        );
        v.bind_bus(String::from("kafka://fdai-events"));
        assert_eq!(
            v.verify_finding_effect(&mut c, true, true),
            Err("vidar_rollback_rehearsal_port_not_bound")
        );
    }

    #[test]
    fn truncated_budget_and_violated_invariants_fail_closed() {
        let mut v = bound_vidar();
        let mut trunc = sample_contract(true);
        assert_eq!(
            v.verify_finding_effect(&mut trunc, true, true),
            Err("fail_closed_truncated_traversal")
        );
        assert!(!trunc.eligible_for_promotion());

        let mut bad_inv = sample_contract(false);
        bad_inv.execution_authority = true;
        assert_eq!(
            v.verify_finding_effect(&mut bad_inv, true, true),
            Err("constitutional_invariants_violated")
        );
        assert!(!bad_inv.eligible_for_promotion());
    }

    #[test]
    fn failed_observation_or_unrehearsed_rollback_prevents_promotion() {
        let mut v = bound_vidar();
        let mut c = sample_contract(false);
        assert_eq!(v.verify_finding_effect(&mut c, false, true), Ok(false));
        assert!(!c.eligible_for_promotion());
        assert_eq!(v.verify_finding_effect(&mut c, true, false), Ok(false));
        assert!(!c.eligible_for_promotion());
    }

    #[test]
    fn fully_verified_finding_and_rollback_contracts_increment_count_and_allow_promotion() {
        let mut v = bound_vidar();
        let contracts = BTreeMap::from([
            (
                String::from("remediate.disable-public-access"),
                String::from("rollback:restore-network-acl"),
            ),
            (
                String::from("remediate.enable-purge-protection"),
                String::from("rollback:snapshot-policy"),
            ),
        ]);
        assert_eq!(v.bind_rollback_contracts(contracts), Ok(()));
        assert_eq!(v.validated_contract_count(), 2);

        let mut c = sample_contract(false);
        assert_eq!(v.verify_finding_effect(&mut c, true, true), Ok(true));
        assert!(c.eligible_for_promotion());
        assert_eq!(v.validated_contract_count(), 3);
    }
}
