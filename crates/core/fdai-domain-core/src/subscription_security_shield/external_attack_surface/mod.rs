// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, zero-I/O External Attack Surface Management (EASM) reasoning engine.
//!
//! Covers:
//! 1. Fail-Closed Authorization Scope Gate & Zero-Credential Sandbox SSRF guard (`scope_gate`)
//! 2. EASM CSV & Tier-2 BYOK JSON normalization, 12-domain attacker-ROI triage,
//!    4-state Outside-In vs Inside-Out Azure ARG reconciliation, perceptual visual
//!    deduplication (`dhash64`), and post-remediation external effect verification (`triage_and_reconcile`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod collectors;
pub mod containment_and_correlation;
pub mod scope_gate;
pub mod triage_and_reconcile;
pub mod visual_probe_vault;

pub use collectors::{
    build_byok_provider_request_spec, evaluate_passive_ct_and_tls_observations,
    evaluate_passive_dns_and_email_hygiene, normalize_ip_reputation_and_eoc_json,
    scan_public_js_bundle_for_secrets, ByokConnectorConfig, ByokEasmProvider,
    ByokProviderRequestSpec, PassiveCtTlsSnapshot, PassiveDnsEmailSnapshot,
    PublicJsSecretFinding,
};
pub use containment_and_correlation::{
    build_heimdall_external_reprobe_receipt, correlate_external_portals_with_entra,
    evaluate_entra_shadow_soak_promotion_gate, propose_sub5m_exposure_containment,
    validate_entra_containment_safeguards, verify_heimdall_reprobe_receipt_integrity,
    HIGH_RISK_DELTA_PORTS,
    ArmPublicExposureDelta, EntraConditionalAccessPosture, EntraContainmentActionKind,
    EntraContainmentSafeguardBundle, ExternalPortalEntraCorrelation,
    HeimdallExternalReprobeReceipt, ShadowContainmentProposal, ShadowDryRunSoakSample,
    ShadowSoakPromotionEvaluation, ACTION_BLOCK_CA_NAMED_LOCATION,
    ACTION_REMOVE_ROGUE_APP_CREDENTIAL, ACTION_REVOKE_ENTRA_SESSIONS,
    SUB5M_CONTAINMENT_SLA_SECONDS,
};
pub use scope_gate::{
    is_blocked_internal_or_special_ip, is_valid_host_label, validate_authorization_scope,
    validate_sandbox_probe_url,
};
pub use triage_and_reconcile::{
    cluster_visual_captures_by_hamming, compute_dhash_64, evaluate_external_surface_observations,
    extract_public_fqdn_from_text, extract_public_ipv4_from_text, hamming_distance_64,
    is_easm_inventory_headers, normalize_byok_easm_json, parse_easm_inventory_csv,
    reconcile_observation_state, verify_external_containment_effect, AzureInsideOutInventory,
    VisualCaptureRef, VisualClusterGroup,
};
pub use visual_probe_vault::{
    build_zero_credential_chromium_plan, EncryptedVisualEvidenceVault, VisualEvidenceMetadata,
    VisualProbeExecutionPlan, VisualProbeJobSpec, VisualVaultCallerRole,
};
