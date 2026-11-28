//! Pure-Rust contracts for the AKS Private Cluster Outbound Connector.
//!
//! Covers placement policies (forbidding default system-node residency),
//! taint/toleration-aware capacity preflight, lightweight Informer `Deployment`
//! vs airgapped `StatefulSet` workload shapes, cluster-wide vs namespace-scoped
//! read-only RBAC profiles, secretless Entra Workload Identity and auto-rotated
//! mTLS authentication, standard vs Cilium egress policies, content-safe
//! lifecycle Event transfer, and Azure IAM least-privilege auditing.
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CRITICAL_ADDONS_TAINT_KEY: &str = "CriticalAddonsOnly";
pub const AKS_POOL_MODE_LABEL: &str = "kubernetes.azure.com/mode";
pub const EXECUTION_AUTHORITY_ANNOTATION: &str = "fdai.dev/execution-authority";
pub const MANAGED_BY_LABEL: &str = "app.kubernetes.io/managed-by";
pub const OBSERVER_FIELD_MANAGER: &str = "fdai-observer-install";
pub const MAX_AUTO_MTLS_TTL_SECONDS: u64 = 86_400;
pub const MAX_EVENT_OBSERVATIONS_PER_BATCH: usize = 256;

pub const FORBIDDEN_OBSERVER_RESOURCES: [&str; 9] = [
    "secrets",
    "configmaps",
    "pods/exec",
    "pods/attach",
    "pods/portforward",
    "nodes/proxy",
    "clusterrolebindings",
    "rolebindings",
    "*",
];

pub const FORBIDDEN_OBSERVER_WRITE_VERBS: [&str; 9] = [
    "create",
    "update",
    "patch",
    "delete",
    "deletecollection",
    "impersonate",
    "bind",
    "escalate",
    "*",
];

pub const FORBIDDEN_SYSTEM_PRIORITIES: [&str; 2] = [
    "system-node-critical",
    "system-cluster-critical",
];

/// Namespaced Kubernetes inventory resources collected by the Observer.
pub const NAMESPACED_INVENTORY_RESOURCES: [(&str, &[&str]); 7] = [
    (
        "",
        &[
            "pods",
            "services",
            "endpoints",
            "persistentvolumeclaims",
            "resourcequotas",
            "limitranges",
        ],
    ),
    ("discovery.k8s.io", &["endpointslices"]),
    ("batch", &["jobs", "cronjobs"]),
    ("apps", &["deployments", "replicasets", "daemonsets", "statefulsets"]),
    ("autoscaling", &["horizontalpodautoscalers"]),
    ("policy", &["poddisruptionbudgets"]),
    ("networking.k8s.io", &["ingresses", "networkpolicies"]),
];

/// Cluster-scoped read-only resources (metadata/topology only, never secrets).
pub const CLUSTER_SCOPED_INVENTORY_RESOURCES: [(&str, &[&str]); 3] = [
    ("", &["namespaces", "nodes", "persistentvolumes"]),
    ("networking.k8s.io", &["ingressclasses"]),
    ("storage.k8s.io", &["storageclasses"]),
];

/// Both legacy core `v1/events` and modern `events.k8s.io/v1` API groups.
pub const EVENT_API_GROUPS: [&str; 2] = ["", "events.k8s.io"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementProfile {
    /// Default production profile: prefer `kubernetes.azure.com/mode=user`, never tolerate system taints.
    #[default]
    UserOrOpsPoolPreferred,
    /// Require a dedicated user/ops node pool selected by explicit label.
    DedicatedOpsPool,
    /// Opt-in fallback for scale-to-zero user-pool clusters: still prefers user pool first,
    /// tolerates `CriticalAddonsOnly=true:NoSchedule` only with explicit operator approval,
    /// and forbids `system-*-critical` priority classes.
    ExplicitSystemFallback,
}

impl PlacementProfile {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserOrOpsPoolPreferred => "user_or_ops_pool_preferred",
            Self::DedicatedOpsPool => "dedicated_ops_pool",
            Self::ExplicitSystemFallback => "explicit_system_fallback",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkloadShape {
    /// Default: lightweight `Deployment` (replicas=1) with SharedInformer (`watch`),
    /// bounded `emptyDir` ring buffer, and `Lease` leader election (no RWO Azure Disk PVC attach delay).
    #[default]
    InformerDeployment,
    /// Opt-in airgapped/offline profile: `StatefulSet` (replicas=1) with `volumeClaimTemplates`.
    AirgappedStatefulSetPvc,
}

impl WorkloadShape {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InformerDeployment => "informer_deployment",
            Self::AirgappedStatefulSetPvc => "airgapped_statefulset_pvc",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RbacProfile {
    /// Full cluster read-only `ClusterRole` (still forbids secrets/configmaps/exec/write).
    ClusterWideReadOnly,
    /// Least-blast-radius enterprise profile: per-namespace `Role`/`RoleBinding` allowlist
    /// (prevents cross-namespace Pod spec plaintext `env` exposure; cluster-scoped node read is opt-in).
    #[default]
    NamespaceScopedAllowlist,
}

impl RbacProfile {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClusterWideReadOnly => "cluster_wide_read_only",
            Self::NamespaceScopedAllowlist => "namespace_scoped_allowlist",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthProfile {
    /// Default AKS secretless authentication via Microsoft Entra Workload ID (OIDC federation).
    #[default]
    EntraWorkloadIdentity,
    /// Short-lived auto-rotated mTLS SVID via SPIFFE/SPIRE or cert-manager CSI driver (<= 24h TTL).
    AutoRotatedMtls,
    /// Legacy static Kubernetes Secret mTLS (deprecated; requires explicit opt-in).
    StaticSecretMtls,
}

impl AuthProfile {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EntraWorkloadIdentity => "entra_workload_identity",
            Self::AutoRotatedMtls => "auto_rotated_mtls",
            Self::StaticSecretMtls => "static_secret_mtls",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkPolicyMode {
    /// Standard Kubernetes `networking.k8s.io/v1` NetworkPolicy.
    StandardNetworkPolicy,
    /// Cilium-native `cilium.io/v2` CiliumNetworkPolicy using `toEntities: ["kube-apiserver"]`.
    #[default]
    CiliumNetworkPolicy,
}

impl NetworkPolicyMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::StandardNetworkPolicy => "standard_network_policy",
            Self::CiliumNetworkPolicy => "cilium_network_policy",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageGapKind {
    CursorExpired,
    ResultLimit,
    WatchReset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IamFindingSeverity {
    Critical,
    High,
    Medium,
    Info,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeTaint {
    pub key: String,
    pub value: String,
    pub effect: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PodToleration {
    pub key: String,
    pub operator: String,
    pub value: Option<String>,
    pub effect: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PodResourceRequests {
    pub cpu_millicores: u64,
    pub memory_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeCapacitySnapshot {
    pub node_name: String,
    pub os: String,
    pub arch: String,
    pub pool_mode: String,
    pub ready: bool,
    pub unschedulable: bool,
    pub deleting: bool,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub taints: Vec<NodeTaint>,
    pub allocatable_cpu_millicores: u64,
    pub allocatable_memory_bytes: u64,
    pub allocatable_pods: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PodUsageSnapshot {
    pub namespace: String,
    pub name: String,
    pub node_name: Option<String>,
    pub phase: String,
    pub cpu_millicores: u64,
    pub memory_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapacityPreflightRequest {
    pub nodes: Vec<NodeCapacitySnapshot>,
    pub pods: Vec<PodUsageSnapshot>,
    pub required: PodResourceRequests,
    #[serde(default)]
    pub node_selector: BTreeMap<String, String>,
    #[serde(default)]
    pub tolerations: Vec<PodToleration>,
    #[serde(default)]
    pub placement_profile: PlacementProfile,
    #[serde(default)]
    pub system_fallback_approved: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapacityPreflightVerdict {
    pub eligible: bool,
    pub selected_pool_class: String,
    pub eligible_node_names: Vec<String>,
    pub skipped_system_tainted_nodes: usize,
    pub skipped_other_tainted_nodes: usize,
    pub user_pool_nodes_total: usize,
    pub blocked_reason: Option<String>,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayPeerRef {
    pub namespace: String,
    pub labels: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntraWorkloadIdentityConfig {
    pub tenant_id: String,
    pub client_id: String,
    pub audience: String,
    pub issuer: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoRotatedMtlsConfig {
    pub issuer_kind: String,
    pub spiffe_trust_domain: String,
    pub max_ttl_seconds: u64,
    pub csi_driver_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObserverInstallationSpec {
    pub target_ref: String,
    pub namespace: String,
    pub name: String,
    pub image: String,
    #[serde(default)]
    pub placement_profile: PlacementProfile,
    #[serde(default)]
    pub system_fallback_approved: bool,
    #[serde(default)]
    pub dedicated_pool_label: Option<(String, String)>,
    #[serde(default)]
    pub priority_class_name: Option<String>,
    #[serde(default)]
    pub workload_shape: WorkloadShape,
    #[serde(default)]
    pub storage_class: Option<String>,
    #[serde(default)]
    pub rbac_profile: RbacProfile,
    #[serde(default)]
    pub allowed_namespaces: Vec<String>,
    #[serde(default)]
    pub include_cluster_node_read: bool,
    #[serde(default)]
    pub auth_profile: AuthProfile,
    #[serde(default)]
    pub entra_workload_identity: Option<EntraWorkloadIdentityConfig>,
    #[serde(default)]
    pub auto_rotated_mtls: Option<AutoRotatedMtlsConfig>,
    #[serde(default)]
    pub static_secret_name: Option<String>,
    #[serde(default)]
    pub static_secret_opt_in: bool,
    #[serde(default)]
    pub network_policy_mode: NetworkPolicyMode,
    pub gateway_origin: String,
    pub gateway_port: u16,
    #[serde(default)]
    pub gateway_cidrs: Vec<String>,
    #[serde(default)]
    pub gateway_peer: Option<GatewayPeerRef>,
    #[serde(default)]
    pub gateway_fqdns: Vec<String>,
    pub api_port: u16,
    #[serde(default)]
    pub api_cidrs: Vec<String>,
    #[serde(default)]
    pub dns_cidrs: Vec<String>,
    pub cpu_request_millicores: u32,
    pub memory_request_mib: u32,
    pub cpu_limit_millicores: u32,
    pub memory_limit_mib: u32,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderedManifestBundle {
    pub schema_version: String,
    pub target_ref: String,
    pub placement_profile: PlacementProfile,
    pub workload_shape: WorkloadShape,
    pub rbac_profile: RbacProfile,
    pub auth_profile: AuthProfile,
    pub network_policy_mode: NetworkPolicyMode,
    pub documents: Vec<serde_json::Value>,
    pub recipe_digest: String,
    pub execution_authority: bool,
    pub approval_required: bool,
    pub warnings: Vec<String>,
    pub security_invariants_verified: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorEnrollment {
    pub principal_ref: String,
    pub auth_profile: AuthProfile,
    pub cluster_ref: String,
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub allowed_namespaces: Vec<String>,
    pub revoked: bool,
    pub issued_at_epoch_s: i64,
    pub expires_at_epoch_s: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleEventObservation {
    pub observation_id: String,
    pub event_uid: String,
    pub object_uid: String,
    pub object_kind: String,
    pub namespace: String,
    pub owner_uid: Option<String>,
    pub reason: String,
    pub event_type: String,
    pub lifecycle_kind: String,
    pub action: String,
    pub api_group: String,
    pub occurred_at_epoch_s: i64,
    pub recorded_at_epoch_s: i64,
    pub occurrence_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleCoverageSegment {
    pub kind: CoverageGapKind,
    pub started_at_epoch_s: i64,
    pub through_at_epoch_s: i64,
    pub previous_resume_token: Option<String>,
    pub detail_code: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleEventCursor {
    pub cluster_ref: String,
    pub sequence: u64,
    pub resume_token: Option<String>,
    pub lease_holder: Option<String>,
    pub lease_until_epoch_s: i64,
    pub coverage_started_at_epoch_s: i64,
    pub coverage_through_at_epoch_s: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleEventBatch {
    pub cluster_ref: String,
    pub expected_sequence: u64,
    pub next_resume_token: Option<String>,
    pub coverage_started_at_epoch_s: i64,
    pub coverage_through_at_epoch_s: i64,
    pub observations: Vec<LifecycleEventObservation>,
    pub incomplete_coverage_segment: Option<LifecycleCoverageSegment>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventAckReceipt {
    pub status: String,
    pub cluster_ref: String,
    pub sequence: u64,
    pub accepted_observations: usize,
    pub coverage_gap_recorded: bool,
    pub idempotent_duplicate: bool,
    pub execution_authority: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureIamBindingObservation {
    pub principal_id: String,
    pub principal_label: String,
    pub role_name: String,
    pub scope: String,
    #[serde(default)]
    pub actions: Vec<String>,
    pub standing: bool,
    pub environment: String,
    pub outbound_connector_only: bool,
    pub explicit_run_command_pin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureIamAuditFinding {
    pub code: String,
    pub severity: IamFindingSeverity,
    pub principal_label: String,
    pub role_name: String,
    pub scope: String,
    pub message: String,
    pub remediation: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AzureIamAuditReport {
    pub compliant: bool,
    pub critical_count: usize,
    pub high_count: usize,
    pub medium_count: usize,
    pub findings: Vec<AzureIamAuditFinding>,
    pub execution_authority: bool,
}

#[must_use]
pub fn is_valid_k8s_dns_label(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 63 {
        return false;
    }
    let first_ok = bytes.first().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let last_ok = bytes.last().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    first_ok
        && last_ok
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

#[must_use]
pub fn is_valid_observer_namespace(namespace: &str) -> bool {
    is_valid_k8s_dns_label(namespace)
        && namespace != "default"
        && namespace != "fdai-runtime"
        && !namespace.starts_with("kube-")
}

#[must_use]
pub fn is_pinned_image_digest(image: &str) -> bool {
    let Some((repo, digest)) = image.split_once("@sha256:") else {
        return false;
    };
    !repo.is_empty()
        && repo.len() <= 440
        && repo
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'/' | b':' | b'_' | b'-'))
        && digest.len() == 64
        && digest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[must_use]
pub fn is_valid_bounded_ipv4_cidr(cidr: &str, min_prefix: u8) -> bool {
    let Some((ip_part, prefix_part)) = cidr.split_once('/') else {
        return false;
    };
    let Ok(prefix) = prefix_part.parse::<u8>() else {
        return false;
    };
    if prefix < min_prefix || prefix > 32 {
        return false;
    }
    let Ok(addr) = ip_part.parse::<std::net::Ipv4Addr>() else {
        return false;
    };
    if addr.is_loopback() || addr.is_multicast() || addr.is_unspecified() {
        return false;
    }
    let host_bits = 32 - u32::from(prefix);
    let ip_u32 = u32::from(addr);
    if host_bits == 32 {
        return false;
    }
    let mask = if host_bits == 0 { u32::MAX } else { !((1_u32 << host_bits) - 1) };
    (ip_u32 & mask) == ip_u32
}

impl ObserverInstallationSpec {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.execution_authority {
            return Err("observer specification must never declare execution_authority=true");
        }
        if self.target_ref.trim().is_empty() {
            return Err("target_ref must be non-empty");
        }
        if !is_valid_observer_namespace(&self.namespace) {
            return Err("observer requires a dedicated non-system namespace");
        }
        if !is_valid_k8s_dns_label(&self.name)
            || !self.name.starts_with("fdai-observer-")
            || self.name.len() > 50
        {
            return Err("observer name must start with 'fdai-observer-' and be a valid DNS label <= 50 chars");
        }
        if !is_pinned_image_digest(&self.image) {
            return Err("observer image must be pinned with an immutable @sha256: digest");
        }
        if !self.gateway_origin.starts_with("https://") {
            return Err("gateway_origin must use https://");
        }
        if self.gateway_port == 0 || self.api_port == 0 {
            return Err("gateway_port and api_port must be in 1..=65535");
        }
        if self.cpu_request_millicores == 0
            || self.memory_request_mib == 0
            || self.cpu_limit_millicores < self.cpu_request_millicores
            || self.memory_limit_mib < self.memory_request_mib
        {
            return Err("invalid container resource requests/limits");
        }
        if let Some(ref pc) = self.priority_class_name {
            if FORBIDDEN_SYSTEM_PRIORITIES.contains(&pc.as_str()) {
                return Err("observer must not use system-node-critical or system-cluster-critical priorityClassName");
            }
        }
        match self.placement_profile {
            PlacementProfile::UserOrOpsPoolPreferred => {
                if self.system_fallback_approved {
                    return Err("system_fallback_approved requires placement_profile=explicit_system_fallback");
                }
            }
            PlacementProfile::DedicatedOpsPool => {
                let Some((ref k, ref v)) = self.dedicated_pool_label else {
                    return Err("dedicated_ops_pool requires dedicated_pool_label");
                };
                if k.trim().is_empty() || v.trim().is_empty() {
                    return Err("dedicated_pool_label key and value must be non-empty");
                }
            }
            PlacementProfile::ExplicitSystemFallback => {
                if !self.system_fallback_approved {
                    return Err("explicit_system_fallback requires system_fallback_approved=true");
                }
                if self.memory_limit_mib > 256 || self.cpu_limit_millicores > 250 {
                    return Err("system fallback profile requires tight resource bounds (<=250m CPU, <=256Mi memory)");
                }
            }
        }
        if self.workload_shape == WorkloadShape::AirgappedStatefulSetPvc {
            let Some(ref sc) = self.storage_class else {
                return Err("airgapped_statefulset_pvc requires storage_class");
            };
            if !is_valid_k8s_dns_label(sc) {
                return Err("storage_class must be a valid Kubernetes DNS label");
            }
        }
        if self.rbac_profile == RbacProfile::NamespaceScopedAllowlist {
            if self.allowed_namespaces.is_empty() {
                return Err("namespace_scoped_allowlist requires at least one allowed namespace");
            }
            for ns in &self.allowed_namespaces {
                if !is_valid_k8s_dns_label(ns) {
                    return Err("allowed_namespaces contains an invalid namespace name");
                }
            }
        }
        match self.auth_profile {
            AuthProfile::EntraWorkloadIdentity => {
                let Some(ref cfg) = self.entra_workload_identity else {
                    return Err("entra_workload_identity requires entra_workload_identity config");
                };
                if cfg.tenant_id.trim().is_empty()
                    || cfg.client_id.trim().is_empty()
                    || cfg.audience.trim().is_empty()
                    || !cfg.issuer.starts_with("https://")
                {
                    return Err("invalid entra_workload_identity configuration");
                }
            }
            AuthProfile::AutoRotatedMtls => {
                let Some(ref cfg) = self.auto_rotated_mtls else {
                    return Err("auto_rotated_mtls requires auto_rotated_mtls config");
                };
                if cfg.issuer_kind.trim().is_empty()
                    || cfg.spiffe_trust_domain.trim().is_empty()
                    || cfg.csi_driver_name.trim().is_empty()
                    || cfg.max_ttl_seconds == 0
                    || cfg.max_ttl_seconds > MAX_AUTO_MTLS_TTL_SECONDS
                {
                    return Err("auto_rotated_mtls requires non-empty CSI/SPIFFE config and TTL <= 86400s");
                }
            }
            AuthProfile::StaticSecretMtls => {
                if !self.static_secret_opt_in {
                    return Err("static_secret_mtls is deprecated and requires explicit static_secret_opt_in=true");
                }
                let Some(ref secret_name) = self.static_secret_name else {
                    return Err("static_secret_mtls requires static_secret_name");
                };
                if !is_valid_k8s_dns_label(secret_name) {
                    return Err("static_secret_name must be a valid DNS label");
                }
            }
        }
        if self.gateway_cidrs.is_empty()
            && self.gateway_peer.is_none()
            && (self.network_policy_mode != NetworkPolicyMode::CiliumNetworkPolicy
                || self.gateway_fqdns.is_empty())
        {
            return Err("gateway destination requires bounded CIDRs, in-cluster peer, or Cilium FQDNs");
        }
        for cidr in &self.gateway_cidrs {
            if !is_valid_bounded_ipv4_cidr(cidr, 16) {
                return Err("gateway_cidrs must be bounded unicast IPv4 CIDRs (/16../32)");
            }
        }
        if let Some(ref peer) = self.gateway_peer {
            if !is_valid_observer_namespace(&peer.namespace) || peer.labels.is_empty() {
                return Err("gateway_peer requires a non-system namespace and at least one pod label");
            }
        }
        if self.network_policy_mode == NetworkPolicyMode::StandardNetworkPolicy
            && self.api_cidrs.is_empty()
        {
            return Err("standard_network_policy requires api_cidrs (use cilium_network_policy for kube-apiserver entity egress)");
        }
        for cidr in &self.api_cidrs {
            if !is_valid_bounded_ipv4_cidr(cidr, 24) {
                return Err("api_cidrs must be bounded unicast IPv4 CIDRs (/24../32)");
            }
        }
        for cidr in &self.dns_cidrs {
            if !is_valid_bounded_ipv4_cidr(cidr, 24) {
                return Err("dns_cidrs must be bounded unicast IPv4 CIDRs (/24../32)");
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn canonical_recipe_digest_hex(&self) -> String {
        let port_gw = self.gateway_port.to_string();
        let port_api = self.api_port.to_string();
        let fallback = if self.system_fallback_approved { "true" } else { "false" };
        let allowed_ns = self.allowed_namespaces.join(",");
        let bytes = crate::canonical_kv_jcs_bytes(&[
            ("allowed_namespaces", &allowed_ns),
            ("api_port", &port_api),
            ("auth_profile", self.auth_profile.as_str()),
            ("gateway_origin", self.gateway_origin.trim()),
            ("gateway_port", &port_gw),
            ("image", self.image.trim()),
            ("name", self.name.trim()),
            ("namespace", self.namespace.trim()),
            ("network_policy_mode", self.network_policy_mode.as_str()),
            ("placement_profile", self.placement_profile.as_str()),
            ("rbac_profile", self.rbac_profile.as_str()),
            ("system_fallback_approved", fallback),
            ("target_ref", self.target_ref.trim()),
            ("workload_shape", self.workload_shape.as_str()),
        ]);
        format!("fnv1a64:{:016x}", crate::canonical_digest_fnv1a64(&bytes))
    }
}

impl LifecycleEventObservation {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.observation_id.trim().is_empty()
            || self.event_uid.trim().is_empty()
            || self.object_uid.trim().is_empty()
            || self.object_kind.trim().is_empty()
            || self.reason.trim().is_empty()
        {
            return Err("event observation identity fields must be non-empty");
        }
        if !EVENT_API_GROUPS.contains(&self.api_group.as_str()) {
            return Err("event api_group must be '' (core v1) or 'events.k8s.io'");
        }
        if self.reason.len() > 128 || self.action.len() > 128 {
            return Err("event reason/action exceeds structured field bound");
        }
        let lower_kind = self.object_kind.to_ascii_lowercase();
        if lower_kind == "secret" || lower_kind == "configmap" {
            return Err("Secret and ConfigMap object events are excluded by privacy boundary");
        }
        if self.occurrence_count == 0 {
            return Err("occurrence_count must be >= 1");
        }
        Ok(())
    }
}

impl ConnectorEnrollment {
    pub fn admit(
        &self,
        principal_ref: &str,
        cluster_ref: &str,
        capability: &str,
        now_epoch_s: i64,
    ) -> Result<(), &'static str> {
        if self.revoked {
            return Err("connector enrollment has been revoked");
        }
        if self.principal_ref != principal_ref {
            return Err("principal mismatch");
        }
        if self.cluster_ref != cluster_ref {
            return Err("cluster scope mismatch");
        }
        if now_epoch_s < self.issued_at_epoch_s || now_epoch_s >= self.expires_at_epoch_s {
            return Err("connector enrollment is expired or not yet valid");
        }
        if !self.capabilities.iter().any(|c| c == capability) {
            return Err("enrollment lacks required capability");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spec() -> ObserverInstallationSpec {
        ObserverInstallationSpec {
            target_ref: String::from("aks://sub-1/rg-prod/aks-private-01"),
            namespace: String::from("fdai-observer"),
            name: String::from("fdai-observer-prod"),
            image: String::from(
                "ghcr.io/fdai/observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            ),
            placement_profile: PlacementProfile::UserOrOpsPoolPreferred,
            system_fallback_approved: false,
            dedicated_pool_label: None,
            priority_class_name: None,
            workload_shape: WorkloadShape::InformerDeployment,
            storage_class: None,
            rbac_profile: RbacProfile::NamespaceScopedAllowlist,
            allowed_namespaces: vec![String::from("payments"), String::from("checkout")],
            include_cluster_node_read: true,
            auth_profile: AuthProfile::EntraWorkloadIdentity,
            entra_workload_identity: Some(EntraWorkloadIdentityConfig {
                tenant_id: String::from("00000000-0000-0000-0000-000000000001"),
                client_id: String::from("00000000-0000-0000-0000-000000000002"),
                audience: String::from("api://AzureADTokenExchange"),
                issuer: String::from("https://eastus.oic.prod-aks.azure.com/0001/0002/"),
            }),
            auto_rotated_mtls: None,
            static_secret_name: None,
            static_secret_opt_in: false,
            network_policy_mode: NetworkPolicyMode::CiliumNetworkPolicy,
            gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
            gateway_port: 8443,
            gateway_cidrs: vec![String::from("10.240.10.0/24")],
            gateway_peer: None,
            gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
            api_port: 443,
            api_cidrs: vec![],
            dns_cidrs: vec![String::from("10.43.0.10/32")],
            cpu_request_millicores: 50,
            memory_request_mib: 64,
            cpu_limit_millicores: 200,
            memory_limit_mib: 128,
            execution_authority: false,
        }
    }

    #[test]
    fn default_modern_profile_validates_and_digests_deterministically() -> Result<(), String> {
        let spec = sample_spec();
        spec.validate().map_err(String::from)?;
        assert_eq!(spec.canonical_recipe_digest_hex(), spec.canonical_recipe_digest_hex());
        assert!(is_valid_observer_namespace("fdai-observer"));
        assert!(!is_valid_observer_namespace("kube-system"));
        assert!(!is_valid_observer_namespace("default"));
        assert!(!is_valid_observer_namespace("fdai-runtime"));
        assert!(is_pinned_image_digest(&spec.image));
        assert!(!is_pinned_image_digest("ghcr.io/fdai/observer:latest"));
        Ok(())
    }

    #[test]
    fn rejects_system_critical_priority_and_unapproved_system_fallback() {
        let mut spec = sample_spec();
        spec.placement_profile = PlacementProfile::ExplicitSystemFallback;
        spec.system_fallback_approved = false;
        assert!(spec.validate().is_err());

        spec.system_fallback_approved = true;
        spec.priority_class_name = Some(String::from("system-node-critical"));
        assert!(spec.validate().is_err());

        spec.priority_class_name = None;
        spec.execution_authority = true;
        assert!(spec.validate().is_err());
    }

    #[test]
    fn rejects_static_mtls_without_explicit_opt_in() {
        let mut spec = sample_spec();
        spec.auth_profile = AuthProfile::StaticSecretMtls;
        spec.static_secret_name = Some(String::from("observer-mtls"));
        spec.static_secret_opt_in = false;
        assert!(spec.validate().is_err());

        spec.static_secret_opt_in = true;
        assert!(spec.validate().is_ok());
    }
}

