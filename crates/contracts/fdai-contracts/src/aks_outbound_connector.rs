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
pub const MAX_ALLOWED_NAMESPACES: usize = 64;
pub const MAX_CIDRS_PER_LIST: usize = 8;
pub const MAX_FQDNS_PER_LIST: usize = 8;
pub const MAX_NODES_PREFLIGHT: usize = 2_048;
pub const MAX_PODS_PREFLIGHT: usize = 20_000;
pub const MAX_TOLERATIONS_PREFLIGHT: usize = 32;
pub const MAX_PLANS_STORED: usize = 1_024;
pub const MAX_SNAPSHOT_RESOURCES: usize = 50_000;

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

pub const FORBIDDEN_EVENT_OBJECT_KINDS: [&str; 6] = [
    "secret",
    "secrets",
    "configmap",
    "configmaps",
    "tokenrequest",
    "certificatesigningrequest",
];

/// Pure-Rust FIPS-180-4 SHA-256 (zero `unsafe`, zero panics, zero external dependencies).
#[must_use]
pub fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
        0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
        0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
        0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
        0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
        0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
        0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
        0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
        0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(input.len() + 72);
    padded.extend_from_slice(input);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0_u32; 64];
        for (i, slot) in w.iter_mut().enumerate().take(16) {
            let off = i * 4;
            *slot = u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0_u8; 32];
    for (idx, word) in h.iter().enumerate() {
        let bytes = word.to_be_bytes();
        out[idx * 4..idx * 4 + 4].copy_from_slice(&bytes);
    }
    out
}

#[must_use]
pub fn sha256_hex(input: &[u8]) -> String {
    let digest = sha256_bytes(input);
    let mut s = String::with_capacity(7 + 64);
    s.push_str("sha256:");
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionBoundary {
    #[default]
    SameSubscription,
    CrossSubscriptionSameTenant,
    CrossTenant,
}

impl SubscriptionBoundary {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SameSubscription => "same_subscription",
            Self::CrossSubscriptionSameTenant => "cross_subscription_same_tenant",
            Self::CrossTenant => "cross_tenant",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentChannel {
    #[default]
    GitOpsPull,
    ExistingVnetRunner,
    ManagedDeploymentHost,
    OneShotRunCommand,
}

impl DeploymentChannel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GitOpsPull => "gitops_pull",
            Self::ExistingVnetRunner => "existing_vnet_runner",
            Self::ManagedDeploymentHost => "managed_deployment_host",
            Self::OneShotRunCommand => "one_shot_run_command",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GatewayExposureKind {
    #[default]
    InternalLoadBalancer,
    VnetPeeringPlusIlb,
    PrivateLinkService,
}

impl GatewayExposureKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InternalLoadBalancer => "internal_load_balancer",
            Self::VnetPeeringPlusIlb => "vnet_peering_plus_ilb",
            Self::PrivateLinkService => "private_link_service",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvisioningScope {
    FdaiSubscription,
    #[default]
    TargetSubscription,
    TargetCluster,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvisioningResourceItem {
    pub resource_id: String,
    pub resource_kind: String,
    pub terraform_type: String,
    pub scope: ProvisioningScope,
    pub required: bool,
    pub reason: String,
    pub rollback_action: String,
}

/// Observed environment topology fed into provisioning/runtime recommendation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeClusterTopologyInput {
    pub cluster_ref: String,
    pub target_ref: String,
    pub fdai_subscription_id: String,
    pub target_subscription_id: String,
    pub target_tenant_id: String,
    pub target_resource_group: String,
    pub target_cluster_name: String,
    pub location: String,
    pub subscription_boundary: SubscriptionBoundary,
    pub gateway_vnet_id: String,
    #[serde(default)]
    pub gateway_vnet_cidrs: Vec<String>,
    pub observer_vnet_id: Option<String>,
    #[serde(default)]
    pub observer_vnet_cidrs: Vec<String>,
    pub vnets_peered: bool,
    pub gitops_available: bool,
    pub gitops_tool: Option<String>,
    pub existing_vnet_runner_available: bool,
    pub run_command_policy_allowed: bool,
    pub private_acr_available: bool,
    pub private_acr_login_server: Option<String>,
    pub cni_data_plane: String,
    pub oidc_workload_identity_enabled: bool,
    pub observer_uami_client_id: Option<String>,
    pub oidc_issuer_url: Option<String>,
    pub has_user_node_pool: bool,
    pub user_node_pool_scaled_to_zero: bool,
    pub system_node_pool_tainted: bool,
    pub observer_namespace: String,
    pub observer_name: String,
    pub observer_image: String,
    pub gateway_origin: String,
    pub gateway_port: u16,
    #[serde(default)]
    pub gateway_cidrs: Vec<String>,
    #[serde(default)]
    pub gateway_fqdns: Vec<String>,
    pub api_port: u16,
    #[serde(default)]
    pub api_cidrs: Vec<String>,
    #[serde(default)]
    pub dns_cidrs: Vec<String>,
    #[serde(default)]
    pub default_allowed_namespaces: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeploymentOptionRecommendation {
    pub option_id: String,
    pub rank: u8,
    pub recommended: bool,
    pub eligible: bool,
    pub requires_supporting_provisioning: bool,
    pub channel: DeploymentChannel,
    pub exposure: GatewayExposureKind,
    pub auth_profile: AuthProfile,
    pub network_policy_mode: NetworkPolicyMode,
    pub placement_profile: PlacementProfile,
    pub rbac_profile: RbacProfile,
    pub workload_shape: WorkloadShape,
    pub summary: String,
    pub tradeoffs: Vec<String>,
    pub blockers: Vec<String>,
    pub supporting_resources: Vec<ProvisioningResourceItem>,
    pub draft_spec: ObserverInstallationSpec,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeRecommendationResponse {
    pub schema_version: String,
    pub cluster_ref: String,
    pub target_subscription_id: String,
    pub subscription_boundary: SubscriptionBoundary,
    pub detected_exposure: GatewayExposureKind,
    pub exposure_reason: String,
    pub recommended_option_id: Option<String>,
    pub options: Vec<DeploymentOptionRecommendation>,
    #[serde(default)]
    pub missing_facts: Vec<String>,
    pub warnings: Vec<String>,
    pub execution_authority: bool,
}

/// Operator's explicit choice & overrides at provisioning or runtime.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDeploymentSelection {
    pub cluster_ref: String,
    pub selected_option_id: String,
    #[serde(default)]
    pub approve_supporting_provisioning: bool,
    pub approved_target_subscription_id: String,
    #[serde(default)]
    pub explicit_run_command_approval: bool,
    #[serde(default)]
    pub override_placement_profile: Option<PlacementProfile>,
    #[serde(default)]
    pub system_fallback_approved: bool,
    #[serde(default)]
    pub override_dedicated_pool_label: Option<(String, String)>,
    #[serde(default)]
    pub override_rbac_profile: Option<RbacProfile>,
    #[serde(default)]
    pub override_allowed_namespaces: Option<Vec<String>>,
    #[serde(default)]
    pub override_auth_profile: Option<AuthProfile>,
    #[serde(default)]
    pub override_workload_shape: Option<WorkloadShape>,
    #[serde(default)]
    pub override_storage_class: Option<String>,
    #[serde(default)]
    pub override_network_policy_mode: Option<NetworkPolicyMode>,
    #[serde(default)]
    pub static_secret_opt_in: bool,
    #[serde(default)]
    pub static_secret_name: Option<String>,
}

/// Verified, SHA-256-sealed deployment + supporting infrastructure plan ready for human approval.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfiguredDeploymentPlan {
    pub schema_version: String,
    pub cluster_ref: String,
    pub target_subscription_id: String,
    pub subscription_boundary: SubscriptionBoundary,
    pub selected_option_id: String,
    pub channel: DeploymentChannel,
    pub exposure: GatewayExposureKind,
    pub supporting_resources: Vec<ProvisioningResourceItem>,
    pub terraform_hcl_plan: String,
    pub rollout_steps: Vec<String>,
    pub rollback_steps: Vec<String>,
    pub final_spec: ObserverInstallationSpec,
    pub observer_bundle: RenderedManifestBundle,
    #[serde(default)]
    pub pending_binding_fields: Vec<String>,
    pub ready_for_cluster_apply: bool,
    pub plan_digest: String,
    pub execution_authority: bool,
    pub approval_required: bool,
}

/// Safe identifier check blocking HCL/shell/log injection (`\n`, `"`, `{`, `}`, `$`, whitespace, control chars).
/// Allows up to 512 bytes to accommodate full Azure ARM resource IDs.
#[must_use]
pub fn is_safe_hcl_identifier(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 512
        && !value.contains("..")
        && bytes.iter().all(|b| {
            b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b':' | b'/')
        })
}

/// Validate observed topology inputs for bounds, HCL safety, and subscription boundary consistency.
pub fn validate_topology_input(input: &RuntimeClusterTopologyInput) -> Result<(), &'static str> {
    for id in [
        input.cluster_ref.as_str(),
        input.fdai_subscription_id.as_str(),
        input.target_subscription_id.as_str(),
        input.target_tenant_id.as_str(),
        input.target_resource_group.as_str(),
        input.target_cluster_name.as_str(),
        input.location.as_str(),
        input.cni_data_plane.as_str(),
        input.gateway_vnet_id.as_str(),
    ] {
        if !is_safe_hcl_identifier(id) {
            return Err("topology identifier contains invalid or unsafe characters");
        }
    }
    if let Some(ref obs_vnet) = input.observer_vnet_id {
        if !is_safe_hcl_identifier(obs_vnet) {
            return Err("observer_vnet_id contains invalid or unsafe characters");
        }
    }
    for cidr in &input.gateway_vnet_cidrs {
        if !is_valid_bounded_ipv4_cidr(cidr, 8) {
            return Err("gateway_vnet_cidrs contains an invalid IPv4 CIDR");
        }
    }
    for cidr in &input.observer_vnet_cidrs {
        if !is_valid_bounded_ipv4_cidr(cidr, 8) {
            return Err("observer_vnet_cidrs contains an invalid IPv4 CIDR");
        }
    }
    if let Some(ref tool) = input.gitops_tool {
        if tool.len() > 64 || tool.chars().any(|c| c.is_control() || matches!(c, '"' | '{' | '}' | '\\' | '$')) {
            return Err("gitops_tool contains unsafe characters");
        }
    }
    if let Some(ref acr) = input.private_acr_login_server {
        if !is_valid_fqdn(acr) {
            return Err("private_acr_login_server must be a valid FQDN");
        }
    }
    if let Some(ref uami) = input.observer_uami_client_id {
        if !is_safe_hcl_identifier(uami) {
            return Err("observer_uami_client_id contains unsafe characters");
        }
    }
    if !is_valid_observer_namespace(&input.observer_namespace) {
        return Err("observer_namespace must be a dedicated non-system namespace");
    }
    if !is_pinned_image_digest(&input.observer_image) {
        return Err("observer_image must be pinned with @sha256:");
    }
    if !is_valid_https_origin(&input.gateway_origin) {
        return Err("gateway_origin must be a valid https:// origin");
    }
    if input.gateway_vnet_cidrs.len() > MAX_CIDRS_PER_LIST
        || input.observer_vnet_cidrs.len() > MAX_CIDRS_PER_LIST
        || input.gateway_cidrs.len() > MAX_CIDRS_PER_LIST
        || input.api_cidrs.len() > MAX_CIDRS_PER_LIST
        || input.dns_cidrs.len() > MAX_CIDRS_PER_LIST
        || input.gateway_fqdns.len() > MAX_FQDNS_PER_LIST
        || input.default_allowed_namespaces.len() > MAX_ALLOWED_NAMESPACES
    {
        return Err("topology input exceeds collection size bounds");
    }
    match input.subscription_boundary {
        SubscriptionBoundary::SameSubscription => {
            if input.fdai_subscription_id != input.target_subscription_id {
                return Err(
                    "subscription_boundary=same_subscription requires fdai_subscription_id == target_subscription_id",
                );
            }
        }
        SubscriptionBoundary::CrossSubscriptionSameTenant | SubscriptionBoundary::CrossTenant => {
            if input.fdai_subscription_id == input.target_subscription_id {
                return Err(
                    "cross-subscription/cross-tenant boundary requires distinct fdai_subscription_id and target_subscription_id",
                );
            }
        }
    }
    Ok(())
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
    pub manifest_digest: String,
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
    #[serde(default)]
    pub last_batch_digest: Option<String>,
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
    #[serde(default)]
    pub data_actions: Vec<String>,
    #[serde(default)]
    pub not_actions: Vec<String>,
    pub standing: bool,
    pub environment: String,
    pub outbound_connector_only: bool,
    pub explicit_run_command_pin: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventorySnapshotResource {
    pub resource_uid: String,
    pub api_version: String,
    pub kind: String,
    pub namespace: String,
    pub name: String,
    pub resource_version: String,
}

impl InventorySnapshotResource {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.resource_uid.trim().is_empty()
            || self.api_version.trim().is_empty()
            || self.kind.trim().is_empty()
            || self.name.trim().is_empty()
            || self.resource_version.trim().is_empty()
        {
            return Err("inventory snapshot resource identity fields must be non-empty");
        }
        let lower_kind = self.kind.to_ascii_lowercase();
        if FORBIDDEN_EVENT_OBJECT_KINDS.contains(&lower_kind.as_str()) {
            return Err("Secret, ConfigMap, TokenRequest, and CSR resources are excluded from snapshots");
        }
        for field in [
            self.resource_uid.as_str(),
            self.api_version.as_str(),
            self.kind.as_str(),
            self.namespace.as_str(),
            self.name.as_str(),
            self.resource_version.as_str(),
        ] {
            if contains_secret_or_control_chars(field) {
                return Err("inventory snapshot resource contains forbidden control or secret markers");
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventorySnapshotSubmission {
    pub cluster_ref: String,
    pub generation_sequence: u64,
    pub observed_at_epoch_s: i64,
    pub producer_revision: String,
    pub resources: Vec<InventorySnapshotResource>,
    pub content_digest: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotAckReceipt {
    pub status: String,
    pub cluster_ref: String,
    pub generation_sequence: u64,
    pub accepted_resources: usize,
    pub content_digest: String,
    pub idempotent_duplicate: bool,
    pub execution_authority: bool,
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
    if addr.is_loopback()
        || addr.is_multicast()
        || addr.is_unspecified()
        || addr.is_link_local()
        || addr.is_broadcast()
    {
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

/// Strict RFC-1123 FQDN validation: forbids wildcards, whitespace, control chars, and IP literals.
#[must_use]
pub fn is_valid_fqdn(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || host.contains('*') || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    labels.iter().all(|label| {
        let bytes = label.as_bytes();
        !bytes.is_empty()
            && bytes.len() <= 63
            && bytes.first().is_some_and(|b| b.is_ascii_alphanumeric())
            && bytes.last().is_some_and(|b| b.is_ascii_alphanumeric())
            && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
    })
}

/// Strict HTTPS origin validation: forbids userinfo (`@`), paths/queries/fragments, control chars,
/// and link-local/IMDS (`169.254.0.0/16`) hosts.
#[must_use]
pub fn is_valid_https_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty()
        || rest.len() > 260
        || rest.contains('@')
        || rest.contains('/')
        || rest.contains('?')
        || rest.contains('#')
        || rest.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let (host, port_opt) = match rest.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    if let Some(p) = port_opt {
        if p.parse::<u16>().ok().filter(|v| *v >= 1).is_none() {
            return false;
        }
    }
    if host.starts_with("169.254.") {
        return false;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        return !ip.is_link_local() && !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast();
    }
    is_valid_fqdn(host)
}

#[must_use]
pub fn contains_secret_or_control_chars(value: &str) -> bool {
    if value.chars().any(char::is_control) {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    lower.contains("bearer ")
        || lower.contains("-----begin ")
        || lower.contains("password=")
        || lower.contains("secret=")
        || value.contains("eyJ")
}

fn validate_unique_cidrs(cidrs: &[String], min_prefix: u8) -> Result<(), &'static str> {
    if cidrs.len() > MAX_CIDRS_PER_LIST {
        return Err("CIDR list exceeds MAX_CIDRS_PER_LIST");
    }
    let mut seen = std::collections::BTreeSet::new();
    for cidr in cidrs {
        if !is_valid_bounded_ipv4_cidr(cidr, min_prefix) {
            return Err("CIDRs must be bounded unicast non-link-local IPv4 CIDRs");
        }
        if !seen.insert(cidr.as_str()) {
            return Err("duplicate CIDR entry is forbidden");
        }
    }
    Ok(())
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
        if !is_valid_https_origin(&self.gateway_origin) {
            return Err("gateway_origin must be a valid https:// origin without credentials, path, query, or IMDS IP");
        }
        if self.gateway_port == 0 || self.gateway_port == 80 || self.api_port == 0 {
            return Err("gateway_port (non-80 HTTPS) and api_port must be in 1..=65535");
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
            if self.allowed_namespaces.len() > MAX_ALLOWED_NAMESPACES {
                return Err("allowed_namespaces exceeds MAX_ALLOWED_NAMESPACES");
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
        validate_unique_cidrs(&self.gateway_cidrs, 16)?;
        if self.gateway_fqdns.len() > MAX_FQDNS_PER_LIST {
            return Err("gateway_fqdns exceeds MAX_FQDNS_PER_LIST");
        }
        let mut seen_fqdns = std::collections::BTreeSet::new();
        for fqdn in &self.gateway_fqdns {
            if !is_valid_fqdn(fqdn) {
                return Err("gateway_fqdns must contain valid RFC-1123 FQDNs without wildcards");
            }
            if !seen_fqdns.insert(fqdn.as_str()) {
                return Err("duplicate gateway_fqdn entry is forbidden");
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
        validate_unique_cidrs(&self.api_cidrs, 24)?;
        validate_unique_cidrs(&self.dns_cidrs, 24)?;
        Ok(())
    }

    #[must_use]
    pub fn canonical_recipe_digest_hex(&self) -> String {
        let canonical = serde_json::to_vec(self).unwrap_or_default();
        sha256_hex(&canonical)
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
        if self.reason.len() > 128 || self.action.len() > 128 || self.namespace.len() > 63 {
            return Err("event reason/action/namespace exceeds structured field bound");
        }
        for field in [
            self.observation_id.as_str(),
            self.event_uid.as_str(),
            self.object_uid.as_str(),
            self.object_kind.as_str(),
            self.namespace.as_str(),
            self.reason.as_str(),
            self.event_type.as_str(),
            self.lifecycle_kind.as_str(),
            self.action.as_str(),
        ] {
            if contains_secret_or_control_chars(field) {
                return Err("event observation contains forbidden control characters or secret-like markers");
            }
        }
        let lower_kind = self.object_kind.to_ascii_lowercase();
        if FORBIDDEN_EVENT_OBJECT_KINDS.contains(&lower_kind.as_str()) {
            return Err("Secret, ConfigMap, TokenRequest, and CSR events are excluded by privacy boundary");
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

    #[test]
    fn redteam_sha256_origin_fqdn_cidr_and_privacy_bounds_hold() {
        // NIST FIPS 180-4 SHA-256("abc")
        assert_eq!(
            sha256_hex(b"abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // Reject userinfo, path, query, IMDS link-local, wildcards
        assert!(!is_valid_https_origin("https://user:pass@gw.internal.local:8443"));
        assert!(!is_valid_https_origin("https://169.254.169.254:443"));
        assert!(!is_valid_https_origin("https://gw.internal.local/path"));
        assert!(!is_valid_fqdn("*.internal.local"));
        assert!(!is_valid_bounded_ipv4_cidr("169.254.169.0/24", 16));

        // Duplicate CIDR rejected
        let mut spec = sample_spec();
        spec.gateway_cidrs = vec![String::from("10.240.10.0/24"), String::from("10.240.10.0/24")];
        assert!(spec.validate().is_err());

        // Privacy / injection rejection on event observation
        let bad_obs = LifecycleEventObservation {
            observation_id: String::from("obs-1"),
            event_uid: String::from("ev-1"),
            object_uid: String::from("uid-1"),
            object_kind: String::from("TokenRequest"),
            namespace: String::from("payments"),
            owner_uid: None,
            reason: String::from("Created"),
            event_type: String::from("Normal"),
            lifecycle_kind: String::from("token"),
            action: String::from("Create"),
            api_group: String::from("events.k8s.io"),
            occurred_at_epoch_s: 1000,
            recorded_at_epoch_s: 1001,
            occurrence_count: 1,
        };
        assert!(bad_obs.validate().is_err());
        assert!(contains_secret_or_control_chars("Bearer abc123"));
        assert!(contains_secret_or_control_chars("line1\nline2"));
    }
}

