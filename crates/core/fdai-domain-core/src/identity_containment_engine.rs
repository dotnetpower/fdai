// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave 1: Identity, Session, OAuth, MFA/CA & Helpdesk Containment Engine (T01, T08, T09, T10).
//!
//! Deterministic T0 identity threat classification, ITSM ticket cross-verification for helpdesk
//! MFA/TAP resets, and Heimdall independent post-action effect verification.

#![forbid(unsafe_code)]

use crate::threat_coverage_control_plane::{ActionExecutionPath, AutonomyClass};
use serde::{Deserialize, Serialize};

const HIGH_RISK_OAUTH_SCOPES: &[&str] = &[
    "Directory.ReadWrite.All",
    "RoleManagement.ReadWrite.Directory",
    "RoleManagement.ReadWrite.All",
    "Application.ReadWrite.All",
    "Mail.ReadWrite",
    "Mail.Read",
    "Mail.Send",
    "MailboxSettings.ReadWrite",
    "Files.ReadWrite.All",
    "Sites.FullControl.All",
    "User.ReadWrite.All",
    "Group.ReadWrite.All",
    "UserAuthenticationMethod.ReadWrite.All",
    "AppRoleAssignment.ReadWrite.All",
    "full_access_as_app",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthGrantObservation {
    pub grant_id: String,
    pub client_id: String,
    pub principal_id: String,
    pub consent_type: String,
    pub scopes: Vec<String>,
    pub app_verified_publisher: bool,
    pub admin_approved_in_catalog: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct IdentityContainmentProposal {
    pub trend_id: &'static str,
    pub action_type: &'static str,
    pub execution_path: ActionExecutionPath,
    pub autonomy_class: AutonomyClass,
    pub severity: &'static str,
    pub matched_signals: Vec<String>,
    pub requires_independent_effect_check: bool,
}

/// Evaluate an Entra `oauth2PermissionGrants` record (T08) deterministically.
#[must_use]
pub fn evaluate_oauth_permission_grant(
    grant: &OAuthGrantObservation,
) -> Option<IdentityContainmentProposal> {
    let mut signals = Vec::new();
    for raw_scope in &grant.scopes {
        for scope in raw_scope.split_ascii_whitespace() {
            if HIGH_RISK_OAUTH_SCOPES
                .iter()
                .any(|risk| scope.eq_ignore_ascii_case(risk))
            {
                let sig = format!("high_risk_scope:{scope}");
                if !signals.contains(&sig) {
                    signals.push(sig);
                }
            }
        }
    }
    if grant.consent_type.eq_ignore_ascii_case("AllPrincipals") && !grant.admin_approved_in_catalog {
        signals.push(String::from("unapproved_tenant_wide_consent"));
    }
    if !grant.app_verified_publisher && !signals.is_empty() {
        signals.push(String::from("unverified_publisher"));
    }
    if signals.is_empty() {
        return None;
    }
    if grant.admin_approved_in_catalog {
        if !grant.app_verified_publisher && grant.consent_type.eq_ignore_ascii_case("AllPrincipals") {
            return Some(IdentityContainmentProposal {
                trend_id: "T08",
                action_type: "remediate.revoke-oauth-consent",
                execution_path: ActionExecutionPath::DirectApi,
                autonomy_class: AutonomyClass::A3H,
                severity: "medium",
                matched_signals: vec![String::from("catalog_approved_unverified_tenant_wide_app")],
                requires_independent_effect_check: true,
            });
        }
        return None;
    }
    Some(IdentityContainmentProposal {
        trend_id: "T08",
        action_type: "remediate.revoke-oauth-consent",
        execution_path: ActionExecutionPath::DirectApi,
        autonomy_class: AutonomyClass::A3E,
        severity: if signals.len() >= 2 { "critical" } else { "high" },
        matched_signals: signals,
        requires_independent_effect_check: true,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MfaCaPostureObservation {
    pub tenant_id: String,
    pub phishing_resistant_mfa_enforced_for_admins: bool,
    pub ca_excluded_privileged_accounts: u64,
    pub high_risk_users_active: u64,
    pub aitm_token_replay_signals: u64,
    pub suspicious_source_ip_present: bool,
}

/// Evaluate Entra MFA/CA policy posture drift and AiTM hijack indicators (T01 & T09).
#[must_use]
pub fn evaluate_mfa_ca_posture_drift(
    obs: &MfaCaPostureObservation,
) -> Vec<IdentityContainmentProposal> {
    let mut proposals = Vec::new();
    if obs.aitm_token_replay_signals > 0 || obs.high_risk_users_active > 0 {
        let mut signals = Vec::new();
        if obs.aitm_token_replay_signals > 0 {
            signals.push(format!("aitm_token_replay:{}", obs.aitm_token_replay_signals));
        }
        if obs.high_risk_users_active > 0 {
            signals.push(format!("risky_users_active:{}", obs.high_risk_users_active));
        }
        proposals.push(IdentityContainmentProposal {
            trend_id: "T01",
            action_type: "remediate.revoke-entra-sessions",
            execution_path: ActionExecutionPath::DirectApi,
            autonomy_class: AutonomyClass::A3E,
            severity: "critical",
            matched_signals: signals,
            requires_independent_effect_check: true,
        });
    }
    if obs.suspicious_source_ip_present && obs.aitm_token_replay_signals > 0 {
        proposals.push(IdentityContainmentProposal {
            trend_id: "T09",
            action_type: "remediate.block-ca-named-location",
            execution_path: ActionExecutionPath::DirectApi,
            autonomy_class: AutonomyClass::A3E,
            severity: "high",
            matched_signals: vec![String::from("aitm_source_ip_block")],
            requires_independent_effect_check: true,
        });
    }
    if !obs.phishing_resistant_mfa_enforced_for_admins || obs.ca_excluded_privileged_accounts > 0 {
        let mut signals = Vec::new();
        if !obs.phishing_resistant_mfa_enforced_for_admins {
            signals.push(String::from("missing_phishing_resistant_admin_mfa"));
        }
        if obs.ca_excluded_privileged_accounts > 0 {
            signals.push(format!(
                "ca_excluded_privileged_accounts:{}",
                obs.ca_excluded_privileged_accounts
            ));
        }
        proposals.push(IdentityContainmentProposal {
            trend_id: "T09",
            action_type: "remediate.enforce-ca-mfa-policy",
            execution_path: ActionExecutionPath::DirectApi,
            autonomy_class: AutonomyClass::A3H,
            severity: "high",
            matched_signals: signals,
            requires_independent_effect_check: true,
        });
    }
    proposals
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpdeskResetAuditEvent {
    pub target_user_id: String,
    pub actor_id: String,
    pub reset_kind: String,
    pub occurred_at_unix_s: u64,
    pub linked_ticket_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovedItsmTicket {
    pub ticket_id: String,
    pub target_user_id: String,
    pub approved_at_unix_s: u64,
    pub expires_at_unix_s: u64,
    pub identity_proofing_verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HelpdeskVerificationResult {
    pub compliant: bool,
    pub violation_reason: Option<&'static str>,
    pub containment_actions: Vec<IdentityContainmentProposal>,
}

/// Cross-check a helpdesk MFA/TAP reset against an approved ITSM ticket (T10).
#[must_use]
pub fn verify_helpdesk_reset_against_ticket(
    event: &HelpdeskResetAuditEvent,
    ticket: Option<&ApprovedItsmTicket>,
) -> HelpdeskVerificationResult {
    let trimmed_linked = event
        .linked_ticket_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let violation = match (trimmed_linked, ticket) {
        (None, _) | (_, None) => Some("missing_approved_itsm_ticket"),
        (Some(linked_id), Some(t)) => {
            let ticket_id = t.ticket_id.trim();
            let event_user = event.target_user_id.trim();
            let ticket_user = t.target_user_id.trim();
            if ticket_id.is_empty() {
                Some("missing_approved_itsm_ticket")
            } else if linked_id != ticket_id {
                Some("ticket_id_mismatch")
            } else if event_user.is_empty()
                || ticket_user.is_empty()
                || !event_user.eq_ignore_ascii_case(ticket_user)
            {
                Some("ticket_target_user_mismatch")
            } else if !t.identity_proofing_verified {
                Some("identity_proofing_not_verified")
            } else if t.expires_at_unix_s < t.approved_at_unix_s
                || event.occurred_at_unix_s < t.approved_at_unix_s
                || event.occurred_at_unix_s > t.expires_at_unix_s
            {
                Some("reset_outside_ticket_window")
            } else {
                None
            }
        }
    };

    if let Some(reason) = violation {
        return HelpdeskVerificationResult {
            compliant: false,
            violation_reason: Some(reason),
            containment_actions: vec![
                IdentityContainmentProposal {
                    trend_id: "T10",
                    action_type: "remediate.revoke-entra-sessions",
                    execution_path: ActionExecutionPath::DirectApi,
                    autonomy_class: AutonomyClass::A3E,
                    severity: "critical",
                    matched_signals: vec![reason.to_string(), event.reset_kind.clone()],
                    requires_independent_effect_check: true,
                },
                IdentityContainmentProposal {
                    trend_id: "T10",
                    action_type: "tool.sync-siem-incident",
                    execution_path: ActionExecutionPath::ToolCall,
                    autonomy_class: AutonomyClass::A1,
                    severity: "high",
                    matched_signals: vec![String::from("helpdesk_social_engineering_alert")],
                    requires_independent_effect_check: false,
                },
            ],
        };
    }

    HelpdeskVerificationResult {
        compliant: true,
        violation_reason: None,
        containment_actions: Vec::new(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityEffectObservation {
    pub observer_principal: String,
    pub executor_principal: String,
    pub revocation_dispatched_unix_s: u64,
    pub observed_sessions_valid_from_unix_s: u64,
    pub post_revoke_token_reuse_count: u64,
    pub target_oauth_grant_still_present: bool,
}

/// Heimdall independent effect verifier for identity containment (Constitution Articles 2 & 7).
pub fn verify_identity_containment_effect(
    obs: &IdentityEffectObservation,
) -> Result<&'static str, &'static str> {
    if obs.observer_principal.trim().is_empty() || obs.executor_principal.trim().is_empty() {
        return Err("missing_principal_identity");
    }
    if obs
        .observer_principal
        .trim()
        .eq_ignore_ascii_case(obs.executor_principal.trim())
    {
        return Err("observer_must_be_independent_from_executor");
    }
    if obs.observed_sessions_valid_from_unix_s < obs.revocation_dispatched_unix_s {
        return Err("session_revocation_timestamp_not_advanced");
    }
    if obs.post_revoke_token_reuse_count > 0 {
        return Err("compromised_token_still_reused");
    }
    if obs.target_oauth_grant_still_present {
        return Err("oauth_grant_still_active");
    }
    Ok("identity_containment_verified")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_overprivilege_triggers_a3e_direct_api_revocation() {
        let grant = OAuthGrantObservation {
            grant_id: String::from("grant-99"),
            client_id: String::from("rogue-app-01"),
            principal_id: String::from("all"),
            consent_type: String::from("AllPrincipals"),
            scopes: vec![String::from("Directory.ReadWrite.All"), String::from("Mail.ReadWrite")],
            app_verified_publisher: false,
            admin_approved_in_catalog: false,
        };
        let proposal = evaluate_oauth_permission_grant(&grant);
        assert!(proposal.is_some());
        if let Some(p) = proposal {
            assert_eq!(p.action_type, "remediate.revoke-oauth-consent");
            assert_eq!(p.autonomy_class, AutonomyClass::A3E);
            assert_eq!(p.execution_path, ActionExecutionPath::DirectApi);
        }
    }

    #[test]
    fn helpdesk_reset_without_valid_ticket_triggers_session_revoke_and_siem_tool() {
        let event = HelpdeskResetAuditEvent {
            target_user_id: String::from("user-exec-1"),
            actor_id: String::from("helpdesk-op-7"),
            reset_kind: String::from("tap_issuance"),
            occurred_at_unix_s: 1_700_000_500,
            linked_ticket_id: None,
        };
        let res = verify_helpdesk_reset_against_ticket(&event, None);
        assert!(!res.compliant);
        assert_eq!(res.violation_reason, Some("missing_approved_itsm_ticket"));
        assert_eq!(res.containment_actions.len(), 2);
        assert_eq!(res.containment_actions[1].execution_path, ActionExecutionPath::ToolCall);
    }

    #[test]
    fn heimdall_effect_verification_enforces_independent_observer_and_zero_reuse() {
        let self_obs = IdentityEffectObservation {
            observer_principal: String::from("thor-sp"),
            executor_principal: String::from("thor-sp"),
            revocation_dispatched_unix_s: 100,
            observed_sessions_valid_from_unix_s: 105,
            post_revoke_token_reuse_count: 0,
            target_oauth_grant_still_present: false,
        };
        assert_eq!(
            verify_identity_containment_effect(&self_obs),
            Err("observer_must_be_independent_from_executor")
        );

        let valid_obs = IdentityEffectObservation {
            observer_principal: String::from("heimdall-reader-sp"),
            executor_principal: String::from("thor-sp"),
            revocation_dispatched_unix_s: 100,
            observed_sessions_valid_from_unix_s: 105,
            post_revoke_token_reuse_count: 0,
            target_oauth_grant_still_present: false,
        };
        assert_eq!(
            verify_identity_containment_effect(&valid_obs),
            Ok("identity_containment_verified")
        );
    }

    #[test]
    fn precision_hardening_catches_space_delimited_scopes_whitespace_tickets_and_case_self_observer() {
        // FN fix: space-delimited Entra scope string + MFA hijack scope
        let grant = OAuthGrantObservation {
            grant_id: String::from("grant-space-01"),
            client_id: String::from("rogue-app-02"),
            principal_id: String::from("user-1"),
            consent_type: String::from("Principal"),
            scopes: vec![String::from("User.Read UserAuthenticationMethod.ReadWrite.All offline_access")],
            app_verified_publisher: true,
            admin_approved_in_catalog: false,
        };
        let p = evaluate_oauth_permission_grant(&grant).expect("must catch space-delimited MFA hijack scope");
        assert!(p.matched_signals.iter().any(|s| s.contains("UserAuthenticationMethod.ReadWrite.All")));

        // FN fix: whitespace-only ticket_id must never match empty ticket
        let event = HelpdeskResetAuditEvent {
            target_user_id: String::from("user-1"),
            actor_id: String::from("op-1"),
            reset_kind: String::from("mfa_reset"),
            occurred_at_unix_s: 1000,
            linked_ticket_id: Some(String::from("   ")),
        };
        let blank_ticket = ApprovedItsmTicket {
            ticket_id: String::from("  "),
            target_user_id: String::from("user-1"),
            approved_at_unix_s: 900,
            expires_at_unix_s: 1100,
            identity_proofing_verified: true,
        };
        let res = verify_helpdesk_reset_against_ticket(&event, Some(&blank_ticket));
        assert!(!res.compliant);
        assert_eq!(res.violation_reason, Some("missing_approved_itsm_ticket"));

        // FN fix: case-variant self-observation must fail Heimdall independence check
        let case_self = IdentityEffectObservation {
            observer_principal: String::from("Thor-SP"),
            executor_principal: String::from("thor-sp"),
            revocation_dispatched_unix_s: 100,
            observed_sessions_valid_from_unix_s: 105,
            post_revoke_token_reuse_count: 0,
            target_oauth_grant_still_present: false,
        };
        assert_eq!(
            verify_identity_containment_effect(&case_self),
            Err("observer_must_be_independent_from_executor")
        );
    }
}
