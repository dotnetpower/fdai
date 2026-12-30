// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic Pure-Rust domain engine for the AKS Private Cluster Outbound Connector.
//!
//! Zero I/O, zero `unsafe`, zero panics. Implements:
//! 1. Taint/toleration- and `nodeSelector`-aware node capacity preflight (fixing the legacy
//!    blanket `or taints` exclusion and preventing silent System Node Pool placement).
//! 2. Hardened Observer manifest rendering (`InformerDeployment` default with `emptyDir` +
//!    `Lease` leader election; `UserOrOpsPoolPreferred` default; `NamespaceScopedAllowlist`
//!    and `ClusterWideReadOnly` RBAC including `events.k8s.io/v1`; secretless
//!    `EntraWorkloadIdentity` & `AutoRotatedMtls`; `CiliumNetworkPolicy` with
//!    `toEntities: ["kube-apiserver"]`).
//! 3. Independent fail-closed apply safety guard (`verify_rendered_bundle`).
//! 4. Azure IAM least-privilege posture auditor (`audit_azure_iam_posture`).
//! 5. Content-safe lifecycle Event cursor & batch admission state machine (`admit_event_batch`).
#![deny(clippy::all)]


use fdai_contracts::aks_outbound_connector::{
    is_pinned_image_digest, is_valid_observer_namespace, sha256_hex, validate_topology_input,
    AuthProfile, AutoRotatedMtlsConfig, AzureIamAuditFinding, AzureIamAuditReport,
    AzureIamBindingObservation, CapacityPreflightRequest, CapacityPreflightVerdict,
    ConfiguredDeploymentPlan, ConnectorEnrollment, DeploymentChannel,
    DeploymentOptionRecommendation, EntraWorkloadIdentityConfig, EventAckReceipt,
    GatewayExposureKind, IamFindingSeverity, InventorySnapshotSubmission, LifecycleEventBatch,
    LifecycleEventCursor, NetworkPolicyMode, NodeTaint, ObserverInstallationSpec,
    PlacementProfile, PodToleration, ProvisioningResourceItem, ProvisioningScope, RbacProfile,
    RenderedManifestBundle, RuntimeClusterTopologyInput, RuntimeDeploymentSelection,
    RuntimeRecommendationResponse, SnapshotAckReceipt, SubscriptionBoundary, WorkloadShape,
    AKS_POOL_MODE_LABEL, CLUSTER_SCOPED_INVENTORY_RESOURCES, CRITICAL_ADDONS_TAINT_KEY,
    EVENT_API_GROUPS, EXECUTION_AUTHORITY_ANNOTATION, FORBIDDEN_OBSERVER_RESOURCES,
    FORBIDDEN_OBSERVER_WRITE_VERBS, FORBIDDEN_SYSTEM_PRIORITIES, MANAGED_BY_LABEL,
    MAX_ALLOWED_NAMESPACES, MAX_EVENT_OBSERVATIONS_PER_BATCH, MAX_NODES_PREFLIGHT,
    MAX_PODS_PREFLIGHT, MAX_SNAPSHOT_RESOURCES, MAX_TOLERATIONS_PREFLIGHT,
    NAMESPACED_INVENTORY_RESOURCES, OBSERVER_FIELD_MANAGER,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

mod part1_is_valid_taint_effect;
#[allow(unused_imports)]
pub use part1_is_valid_taint_effect::{is_valid_taint_effect, is_valid_toleration_operator, compute_manifest_digest, batch_content_digest, observer_key_secret_name, tolerates_taint, tolerates_all_taints, evaluate_node_capacity, render_observer_bundle, verify_rendered_bundle};
#[allow(unused_imports)]
use part1_is_valid_taint_effect::{FORBIDDEN_STANDING_AZURE_ROLES, ALLOWED_RENDERED_KINDS, FORBIDDEN_BOUND_ROLE_NAMES, is_system_critical_taint, observer_labels, observer_annotations, build_read_only_rules, build_cluster_metadata_only_rules, build_pod_spec, build_network_policy_document, verify_container_pss_restricted};
mod part2_audit_azure_iam_posture;
#[allow(unused_imports)]
pub use part2_audit_azure_iam_posture::{audit_azure_iam_posture, admit_event_batch, cidr_v4_overlaps, decide_gateway_exposure_from_topology, recommend_runtime_deployment_options, admit_inventory_snapshot, verify_configured_deployment_plan, configure_runtime_deployment};
#[allow(unused_imports)]
use part2_audit_azure_iam_posture::{parse_ipv4_octets, parse_ipv4_cidr_range, any_cidr_overlap, build_supporting_resources, build_draft_spec, sanitize_hcl_label, render_supporting_terraform_hcl, compute_configured_plan_digest};

#[cfg(test)]
mod tests;
