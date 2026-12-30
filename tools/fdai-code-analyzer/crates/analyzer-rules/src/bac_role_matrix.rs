// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Multi-Role Broken Access Control (BACAgent CCS'26) & Demand-Driven Path Validator
//! (RepoAudit ICML'25) Pure-Rust Engine (`bac_role_matrix.rs`).
//!
//! Catches authorization & ownership flaws (CWE-862/863/639) where syntactic SAST is blind,
//! and filters infeasible interprocedural paths using bounded constraint satisfiability.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Sensitivity class of a backend HTTP/RPC endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointSensitivity {
    PublicRead,
    TenantScopedRead,
    TenantScopedWrite,
    AdminPrivileged,
}

/// Static endpoint route + authorization metadata extracted from handlers/middleware.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointAccessSpec {
    pub endpoint_id: String,
    pub path: String,
    pub sensitivity: EndpointSensitivity,
    pub required_roles: Vec<String>,
    pub checks_object_ownership: bool,
    pub mutates_state: bool,
}

/// Verified Broken Access Control finding (CWE-862 / CWE-863 / CWE-639).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BacViolationFinding {
    pub finding_id: String,
    pub endpoint_id: String,
    pub cwe_id: &'static str,
    pub kind: &'static str,
    pub detail: String,
    pub execution_authority: bool,
    pub shadow_only: bool,
}

/// Evaluates an endpoint inventory against multi-role & object-ownership access control invariants.
#[must_use]
pub fn evaluate_bac_role_matrix(
    endpoints: &[EndpointAccessSpec],
    privileged_roles: &BTreeSet<String>,
) -> Vec<BacViolationFinding> {
    let mut findings = Vec::new();
    for ep in endpoints {
        match ep.sensitivity {
            EndpointSensitivity::PublicRead => {
                if ep.mutates_state {
                    findings.push(BacViolationFinding {
                        finding_id: format!("BAC-PUBWRITE-{}", ep.endpoint_id),
                        endpoint_id: ep.endpoint_id.clone(),
                        cwe_id: "CWE-862",
                        kind: "public_route_mutates_state",
                        detail: format!(
                            "Endpoint `{}` ({}) is marked PublicRead but performs state mutation.",
                            ep.endpoint_id, ep.path
                        ),
                        execution_authority: false,
                        shadow_only: true,
                    });
                }
            }
            EndpointSensitivity::TenantScopedRead | EndpointSensitivity::TenantScopedWrite => {
                if ep.required_roles.is_empty() {
                    findings.push(BacViolationFinding {
                        finding_id: format!("BAC-NOAUTH-{}", ep.endpoint_id),
                        endpoint_id: ep.endpoint_id.clone(),
                        cwe_id: "CWE-862",
                        kind: "missing_authorization_check",
                        detail: format!(
                            "Tenant-scoped endpoint `{}` ({}) lacks any required role check.",
                            ep.endpoint_id, ep.path
                        ),
                        execution_authority: false,
                        shadow_only: true,
                    });
                }
                if !ep.checks_object_ownership {
                    findings.push(BacViolationFinding {
                        finding_id: format!("BAC-IDOR-{}", ep.endpoint_id),
                        endpoint_id: ep.endpoint_id.clone(),
                        cwe_id: "CWE-639",
                        kind: "missing_object_ownership_idor",
                        detail: format!(
                            "Tenant-scoped endpoint `{}` ({}) does not verify object ownership (IDOR risk).",
                            ep.endpoint_id, ep.path
                        ),
                        execution_authority: false,
                        shadow_only: true,
                    });
                }
            }
            EndpointSensitivity::AdminPrivileged => {
                let has_priv = ep
                    .required_roles
                    .iter()
                    .any(|r| privileged_roles.contains(r));
                if !has_priv {
                    findings.push(BacViolationFinding {
                        finding_id: format!("BAC-VERTESC-{}", ep.endpoint_id),
                        endpoint_id: ep.endpoint_id.clone(),
                        cwe_id: "CWE-863",
                        kind: "vertical_privilege_escalation",
                        detail: format!(
                            "Admin endpoint `{}` ({}) permits access without a privileged role.",
                            ep.endpoint_id, ep.path
                        ),
                        execution_authority: false,
                        shadow_only: true,
                    });
                }
            }
        }
    }
    findings
}

/// Bounded linear constraint along a candidate interprocedural bug path (RepoAudit ICML'25).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathVarBound {
    pub var: String,
    pub min_inclusive: i64,
    pub max_inclusive: i64,
}

/// Demand-driven interprocedural summary cache + path-condition satisfiability validator.
#[derive(Clone, Debug, Default)]
pub struct RepoAuditPathValidator {
    summary_cache: BTreeMap<String, bool>,
}

impl RepoAuditPathValidator {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks whether all variable bounds along a path admit a non-empty intersection
    /// (filtering contradictory infeasible paths like `x >= 10 && x <= 5`).
    #[must_use]
    pub fn validate_path_satisfiability(
        &mut self,
        path_key: &str,
        constraints: &[PathVarBound],
    ) -> bool {
        if let Some(&cached) = self.summary_cache.get(path_key) {
            return cached;
        }
        let mut merged: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
        let mut sat = true;
        for c in constraints {
            if c.min_inclusive > c.max_inclusive {
                sat = false;
                break;
            }
            let entry = merged
                .entry(c.var.as_str())
                .or_insert((i64::MIN, i64::MAX));
            entry.0 = entry.0.max(c.min_inclusive);
            entry.1 = entry.1.min(c.max_inclusive);
            if entry.0 > entry.1 {
                sat = false;
                break;
            }
        }
        self.summary_cache.insert(path_key.to_owned(), sat);
        sat
    }

    #[must_use]
    pub fn cached_summary_count(&self) -> usize {
        self.summary_cache.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bac_matrix_detects_missing_auth_idor_and_vertical_escalation_with_zero_fp() {
        let priv_roles = BTreeSet::from([String::from("platform_admin"), String::from("owner")]);
        let endpoints = vec![
            EndpointAccessSpec {
                endpoint_id: String::from("ep-admin-bad"),
                path: String::from("/api/v1/admin/rotate"),
                sensitivity: EndpointSensitivity::AdminPrivileged,
                required_roles: vec![String::from("viewer")],
                checks_object_ownership: true,
                mutates_state: true,
            },
            EndpointAccessSpec {
                endpoint_id: String::from("ep-tenant-idor"),
                path: String::from("/api/v1/tenants/{id}/secrets"),
                sensitivity: EndpointSensitivity::TenantScopedRead,
                required_roles: vec![String::from("member")],
                checks_object_ownership: false,
                mutates_state: false,
            },
            EndpointAccessSpec {
                endpoint_id: String::from("ep-admin-safe"),
                path: String::from("/api/v1/admin/health"),
                sensitivity: EndpointSensitivity::AdminPrivileged,
                required_roles: vec![String::from("platform_admin")],
                checks_object_ownership: true,
                mutates_state: false,
            },
        ];
        let hits = evaluate_bac_role_matrix(&endpoints, &priv_roles);
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|h| h.cwe_id == "CWE-863"));
        assert!(hits.iter().any(|h| h.cwe_id == "CWE-639"));
        assert!(hits.iter().all(|h| !h.execution_authority && h.shadow_only));
    }

    #[test]
    fn repo_audit_validator_prunes_unsatisfiable_path_and_caches_summary() {
        let mut validator = RepoAuditPathValidator::new();
        let unsat = vec![
            PathVarBound {
                var: String::from("len"),
                min_inclusive: 100,
                max_inclusive: 500,
            },
            PathVarBound {
                var: String::from("len"),
                min_inclusive: 0,
                max_inclusive: 64,
            },
        ];
        assert!(!validator.validate_path_satisfiability("fn_a->fn_b", &unsat));
        assert_eq!(validator.cached_summary_count(), 1);

        let sat = vec![
            PathVarBound {
                var: String::from("len"),
                min_inclusive: 16,
                max_inclusive: 128,
            },
            PathVarBound {
                var: String::from("len"),
                min_inclusive: 64,
                max_inclusive: 256,
            },
        ];
        assert!(validator.validate_path_satisfiability("fn_c->fn_d", &sat));
        assert_eq!(validator.cached_summary_count(), 2);
    }
}
