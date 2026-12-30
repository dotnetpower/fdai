// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_audit_azure_iam_posture` split from `aks_outbound_connector`.

#[allow(unused_imports)]
use super::*;


/// Audit Azure IAM role assignments and actions for AKS Private Cluster least-privilege compliance.
#[must_use]
pub fn audit_azure_iam_posture(bindings: &[AzureIamBindingObservation]) -> AzureIamAuditReport {
    let mut findings: Vec<AzureIamAuditFinding> = Vec::new();

    for b in bindings {
        let role_lower = b.role_name.to_ascii_lowercase();
        let is_prod = b.environment.eq_ignore_ascii_case("prod")
            || b.environment.eq_ignore_ascii_case("production");

        if b.standing && FORBIDDEN_STANDING_AZURE_ROLES.contains(&role_lower.as_str()) {
            findings.push(AzureIamAuditFinding {
                code: String::from("IAM-FORBIDDEN-STANDING-ROLE"),
                severity: IamFindingSeverity::Critical,
                principal_label: b.principal_label.clone(),
                role_name: b.role_name.clone(),
                scope: b.scope.clone(),
                message: format!(
                    "Standing '{}' assignment violates FDAI safety floor",
                    b.role_name
                ),
                remediation: String::from(
                    "Replace with scoped FDAI custom role or time-bounded Entra PIM",
                ),
            });
        }

        if b.standing
            && (role_lower == "azure kubernetes service cluster admin role"
                || (is_prod && role_lower == "azure kubernetes service rbac cluster admin"))
        {
            findings.push(AzureIamAuditFinding {
                code: String::from("IAM-AKS-STANDING-CLUSTER-ADMIN"),
                severity: IamFindingSeverity::Critical,
                principal_label: b.principal_label.clone(),
                role_name: b.role_name.clone(),
                scope: b.scope.clone(),
                message: format!(
                    "Standing '{}' creates full-cluster blast radius or admin-kubeconfig bypass",
                    b.role_name
                ),
                remediation: String::from(
                    "Use GitOps PR (Flux/ArgoCD) for observer installation or time-bounded Entra PIM for break-glass bootstrap",
                ),
            });
        }

        if b.standing
            && (role_lower.contains("key vault secrets")
                || role_lower == "key vault administrator")
        {
            findings.push(AzureIamAuditFinding {
                code: String::from("IAM-KEYVAULT-SECRET-ROLE"),
                severity: IamFindingSeverity::Critical,
                principal_label: b.principal_label.clone(),
                role_name: b.role_name.clone(),
                scope: b.scope.clone(),
                message: format!(
                    "Standing '{}' grants direct Key Vault secret data-plane access",
                    b.role_name
                ),
                remediation: String::from(
                    "Remove standing Key Vault secret roles from observer/reader principals",
                ),
            });
        }

        for data_act in &b.data_actions {
            let da_lower = data_act.to_ascii_lowercase();
            if da_lower == "*"
                || da_lower == "*/*"
                || da_lower == "microsoft.keyvault/*"
                || da_lower == "microsoft.keyvault/vaults/*"
                || da_lower.contains("microsoft.keyvault/vaults/secrets/getsecret/action")
                || da_lower.contains("microsoft.keyvault/vaults/secrets/setsecret/action")
                || da_lower.contains("microsoft.keyvault/vaults/secrets/delete/action")
                || da_lower.contains("microsoft.keyvault/vaults/secrets/read")
                || da_lower.contains("microsoft.keyvault/vaults/secrets/*")
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-KEYVAULT-SECRET-DATA-ACTION"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: format!("Forbidden secret data_action '{}' granted", data_act),
                    remediation: String::from(
                        "Remove Key Vault secret data_actions; observer/reader never reads secret values",
                    ),
                });
            }
        }

        for action in &b.actions {
            let act_lower = action.to_ascii_lowercase();
            if act_lower == "*"
                || act_lower == "*/*"
                || act_lower == "*/write"
                || act_lower == "*/delete"
                || act_lower == "microsoft.containerservice/*"
                || act_lower == "microsoft.containerservice/managedclusters/*"
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-AKS-WILDCARD-ACTION"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: format!(
                        "Wildcard action '{}' implicitly grants runCommand and cluster admin credentials",
                        action
                    ),
                    remediation: String::from(
                        "Replace wildcard ContainerService action with explicit minimal read actions",
                    ),
                });
            }
            if act_lower
                == "microsoft.containerservice/managedclusters/listclusteradmincredential/action"
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-AKS-ADMIN-CREDENTIAL-ACTION"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: String::from(
                        "listClusterAdminCredential/action grants cluster-admin certificate bypass",
                    ),
                    remediation: String::from(
                        "Disable AKS local accounts and remove listClusterAdminCredential/action",
                    ),
                });
            }
            if act_lower.ends_with("/listkeys/action") || act_lower.ends_with("/listsecrets/action")
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-SECRET-EXPORT-ACTION"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: format!("Forbidden secret/key export action '{}' granted", action),
                    remediation: String::from(
                        "Remove listKeys/listSecrets actions; rely on Workload Identity / Managed Identity",
                    ),
                });
            }
            if b.outbound_connector_only
                && act_lower
                    == "microsoft.containerservice/managedclusters/listclusterusercredential/action"
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-AKS-UNNECESSARY-KUBECONFIG-ACTION"),
                    severity: IamFindingSeverity::High,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: String::from(
                        "listClusterUserCredential/action is unnecessary on outbound-connector-only private AKS clusters",
                    ),
                    remediation: String::from(
                        "Split listClusterUserCredential/action into an opt-in direct-API role and exclude it from outbound-only clusters",
                    ),
                });
            }
            if act_lower == "microsoft.containerservice/managedclusters/runcommand/action"
                && (b.standing || !b.explicit_run_command_pin)
            {
                findings.push(AzureIamAuditFinding {
                    code: String::from("IAM-AKS-STANDING-RUN-COMMAND"),
                    severity: IamFindingSeverity::Critical,
                    principal_label: b.principal_label.clone(),
                    role_name: b.role_name.clone(),
                    scope: b.scope.clone(),
                    message: String::from(
                        "AKS runCommand/action grants arbitrary kubectl execution and must never be standing or unpinned",
                    ),
                    remediation: String::from(
                        "Restrict runCommand/action to explicit one-shot PIM-gated bootstrap only",
                    ),
                });
            }
        }
    }

    let critical_count = findings
        .iter()
        .filter(|f| f.severity == IamFindingSeverity::Critical)
        .count();
    let high_count = findings
        .iter()
        .filter(|f| f.severity == IamFindingSeverity::High)
        .count();
    let medium_count = findings
        .iter()
        .filter(|f| f.severity == IamFindingSeverity::Medium)
        .count();

    AzureIamAuditReport {
        compliant: critical_count == 0 && high_count == 0,
        critical_count,
        high_count,
        medium_count,
        findings,
        execution_authority: false,
    }
}

/// Deterministic admission & cursor progression for outbound Kubernetes Lifecycle Events.
pub fn admit_event_batch(
    enrollment: &ConnectorEnrollment,
    principal_ref: &str,
    cursor: &LifecycleEventCursor,
    batch: &LifecycleEventBatch,
    now_epoch_s: i64,
) -> Result<(LifecycleEventCursor, EventAckReceipt), &'static str> {
    enrollment.admit(principal_ref, &batch.cluster_ref, "lifecycle.events", now_epoch_s)?;
    if cursor.cluster_ref != batch.cluster_ref {
        return Err("cursor cluster_ref mismatch");
    }
    if batch.observations.len() > MAX_EVENT_OBSERVATIONS_PER_BATCH {
        return Err("event batch exceeds MAX_EVENT_OBSERVATIONS_PER_BATCH");
    }
    if batch.coverage_through_at_epoch_s < batch.coverage_started_at_epoch_s {
        return Err("invalid coverage time range");
    }
    if batch.coverage_through_at_epoch_s > now_epoch_s + 60 {
        return Err("future observation timestamp rejected");
    }

    let mut seen_obs_ids: BTreeSet<&str> = BTreeSet::new();
    let mut seen_event_uids: BTreeSet<&str> = BTreeSet::new();
    for obs in &batch.observations {
        obs.validate()?;
        if !seen_obs_ids.insert(obs.observation_id.as_str()) {
            return Err("duplicate observation_id within single event batch");
        }
        if !seen_event_uids.insert(obs.event_uid.as_str()) {
            return Err("duplicate event_uid within single event batch");
        }
        if obs.occurred_at_epoch_s > obs.recorded_at_epoch_s + 60
            || obs.recorded_at_epoch_s > now_epoch_s + 60
        {
            return Err("observation timestamp causality or future clock bound violated");
        }
        if !enrollment.allowed_namespaces.is_empty()
            && !obs.namespace.is_empty()
            && !enrollment
                .allowed_namespaces
                .iter()
                .any(|ns| ns == &obs.namespace)
        {
            return Err("observation namespace outside enrollment allowlist");
        }
    }

    let incoming_digest = batch_content_digest(batch);

    // Content-bound idempotent duplicate detection for lost-response retries.
    if batch.expected_sequence.checked_add(1) == Some(cursor.sequence)
        && batch.next_resume_token == cursor.resume_token
        && batch.coverage_through_at_epoch_s == cursor.coverage_through_at_epoch_s
    {
        if cursor.last_batch_digest.as_deref() != Some(incoming_digest.as_str()) {
            return Err("same-sequence different-content replay rejected");
        }
        return Ok((
            cursor.clone(),
            EventAckReceipt {
                status: String::from("duplicate_acknowledged"),
                cluster_ref: batch.cluster_ref.clone(),
                sequence: cursor.sequence,
                accepted_observations: 0,
                coverage_gap_recorded: batch.incomplete_coverage_segment.is_some(),
                idempotent_duplicate: true,
                execution_authority: false,
            },
        ));
    }

    // Active cursor lease ownership is required for every non-duplicate write.
    if cursor.lease_holder.as_deref() != Some(principal_ref)
        || cursor.lease_until_epoch_s <= now_epoch_s
    {
        return Err("active cursor lease held by caller is required before submitting events");
    }

    if batch.expected_sequence != cursor.sequence {
        return Err("stale or out-of-order expected_sequence rejected");
    }

    let next_sequence = cursor
        .sequence
        .checked_add(1)
        .ok_or("cursor sequence overflow")?;

    let updated = LifecycleEventCursor {
        cluster_ref: cursor.cluster_ref.clone(),
        sequence: next_sequence,
        resume_token: batch.next_resume_token.clone(),
        lease_holder: None,
        lease_until_epoch_s: 0,
        coverage_started_at_epoch_s: if cursor.coverage_started_at_epoch_s == 0 {
            batch.coverage_started_at_epoch_s
        } else {
            cursor.coverage_started_at_epoch_s
        },
        coverage_through_at_epoch_s: batch.coverage_through_at_epoch_s,
        last_batch_digest: Some(incoming_digest),
    };

    Ok((
        updated,
        EventAckReceipt {
            status: String::from("accepted"),
            cluster_ref: batch.cluster_ref.clone(),
            sequence: next_sequence,
            accepted_observations: batch.observations.len(),
            coverage_gap_recorded: batch.incomplete_coverage_segment.is_some(),
            idempotent_duplicate: false,
            execution_authority: false,
        },
    ))
}

pub(super) fn parse_ipv4_octets(ip_str: &str) -> Result<u32, &'static str> {
    let mut parts = ip_str.split('.');
    let o0: u8 = parts
        .next()
        .ok_or("invalid IPv4 address")?
        .parse()
        .map_err(|_| "invalid IPv4 address")?;
    let o1: u8 = parts
        .next()
        .ok_or("invalid IPv4 address")?
        .parse()
        .map_err(|_| "invalid IPv4 address")?;
    let o2: u8 = parts
        .next()
        .ok_or("invalid IPv4 address")?
        .parse()
        .map_err(|_| "invalid IPv4 address")?;
    let o3: u8 = parts
        .next()
        .ok_or("invalid IPv4 address")?
        .parse()
        .map_err(|_| "invalid IPv4 address")?;
    if parts.next().is_some() {
        return Err("invalid IPv4 address");
    }
    Ok(u32::from_be_bytes([o0, o1, o2, o3]))
}

pub(super) fn parse_ipv4_cidr_range(cidr: &str) -> Result<(u32, u32), &'static str> {
    let Some((ip_str, prefix_str)) = cidr.split_once('/') else {
        return Err("invalid IPv4 CIDR syntax");
    };
    let ip_u32 = parse_ipv4_octets(ip_str)?;
    let prefix: u8 = prefix_str.parse().map_err(|_| "invalid IPv4 prefix")?;
    if prefix > 32 {
        return Err("IPv4 prefix out of bounds");
    }
    let mask = if prefix == 0 {
        0_u32
    } else {
        u32::MAX << (32 - u32::from(prefix))
    };
    let start = ip_u32 & mask;
    let end = start | (!mask);
    Ok((start, end))
}

/// Returns true if two IPv4 CIDRs overlap (or conservatively true on malformed CIDR).
#[must_use]
pub fn cidr_v4_overlaps(left: &str, right: &str) -> bool {
    let (Ok((a_start, a_end)), Ok((b_start, b_end))) =
        (parse_ipv4_cidr_range(left), parse_ipv4_cidr_range(right))
    else {
        return true;
    };
    a_start <= b_end && b_start <= a_end
}

pub(super) fn any_cidr_overlap(left: &[String], right: &[String]) -> bool {
    if left.is_empty() || right.is_empty() {
        return true;
    }
    left.iter()
        .any(|a| right.iter().any(|b| cidr_v4_overlaps(a, b)))
}

/// Determine the safest reachable gateway exposure from observed network topology.
#[must_use]
pub fn decide_gateway_exposure_from_topology(
    input: &RuntimeClusterTopologyInput,
) -> (GatewayExposureKind, &'static str) {
    if input.subscription_boundary == SubscriptionBoundary::CrossTenant {
        return (
            GatewayExposureKind::PrivateLinkService,
            "cross_tenant_requires_private_link_service",
        );
    }
    let Some(ref obs_vnet) = input.observer_vnet_id else {
        return (
            GatewayExposureKind::PrivateLinkService,
            "observer_network_unreadable",
        );
    };
    if obs_vnet.eq_ignore_ascii_case(&input.gateway_vnet_id) {
        return (GatewayExposureKind::InternalLoadBalancer, "same_network");
    }
    if input.vnets_peered {
        return (GatewayExposureKind::InternalLoadBalancer, "peered");
    }
    if any_cidr_overlap(&input.gateway_vnet_cidrs, &input.observer_vnet_cidrs) {
        return (GatewayExposureKind::PrivateLinkService, "address_overlap");
    }
    if input.subscription_boundary == SubscriptionBoundary::CrossSubscriptionSameTenant {
        return (
            GatewayExposureKind::PrivateLinkService,
            "cross_subscription_private_link_isolation",
        );
    }
    (GatewayExposureKind::VnetPeeringPlusIlb, "peering_possible")
}

pub(super) fn build_supporting_resources(
    input: &RuntimeClusterTopologyInput,
    channel: DeploymentChannel,
    exposure: GatewayExposureKind,
    auth_profile: AuthProfile,
    placement_profile: PlacementProfile,
) -> Vec<ProvisioningResourceItem> {
    let mut resources: Vec<ProvisioningResourceItem> = Vec::new();

    match exposure {
        GatewayExposureKind::InternalLoadBalancer => {}
        GatewayExposureKind::VnetPeeringPlusIlb => {
            resources.push(ProvisioningResourceItem {
                resource_id: format!("peer-fdai-to-{}", input.target_cluster_name),
                resource_kind: String::from("VNet Peering (FDAI -> Target)"),
                terraform_type: String::from("azurerm_virtual_network_peering"),
                scope: ProvisioningScope::FdaiSubscription,
                required: true,
                reason: String::from("Disjoint VNet address spaces require bidirectional peering to reach Gateway ILB"),
                rollback_action: String::from("Delete bidirectional VNet peering links"),
            });
            resources.push(ProvisioningResourceItem {
                resource_id: format!("peer-{}-to-fdai", input.target_cluster_name),
                resource_kind: String::from("VNet Peering (Target -> FDAI)"),
                terraform_type: String::from("azurerm_virtual_network_peering"),
                scope: ProvisioningScope::TargetSubscription,
                required: true,
                reason: String::from("Target VNet peering peer-back to reach FDAI Gateway ILB"),
                rollback_action: String::from("Delete target-side VNet peering link"),
            });
        }
        GatewayExposureKind::PrivateLinkService => {
            resources.push(ProvisioningResourceItem {
                resource_id: format!("pl-fdai-gw-{}", input.target_cluster_name),
                resource_kind: String::from("Azure Private Link Service (Gateway)"),
                terraform_type: String::from("azurerm_private_link_service"),
                scope: ProvisioningScope::FdaiSubscription,
                required: true,
                reason: String::from(
                    "Cross-subscription, cross-tenant, or overlapping CIDR connectivity without VNet peering",
                ),
                rollback_action: String::from("Reject endpoint connection and remove PLS subscription approval"),
            });
            resources.push(ProvisioningResourceItem {
                resource_id: format!("pep-fdai-gw-{}", input.target_cluster_name),
                resource_kind: String::from("Private Endpoint + Private DNS A Record"),
                terraform_type: String::from("azurerm_private_endpoint"),
                scope: ProvisioningScope::TargetSubscription,
                required: true,
                reason: String::from("Expose FDAI Gateway privately inside the target AKS VNet"),
                rollback_action: String::from("Delete Private Endpoint and Private DNS A record"),
            });
        }
    }

    if auth_profile == AuthProfile::EntraWorkloadIdentity && input.observer_uami_client_id.is_none()
    {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("id-fdai-obs-{}", input.target_cluster_name),
            resource_kind: String::from("Observer User-Assigned Managed Identity (Zero Azure RBAC) + OIDC Federated Credential"),
            terraform_type: String::from("azurerm_user_assigned_identity"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from("Secretless Microsoft Entra Workload Identity authentication to FDAI Gateway"),
            rollback_action: String::from("Delete federated credential and UAMI"),
        });
    }

    if !input.private_acr_available {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("acr-fdai-mirror-{}", input.target_cluster_name),
            resource_kind: String::from("Private ACR Image Mirror + kubelet AcrPull Role"),
            terraform_type: String::from("azurerm_container_registry"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from("Private AKS clusters without public registry egress need a private ACR mirror"),
            rollback_action: String::from("Remove AcrPull role assignment and mirror repository"),
        });
    }

    if !input.has_user_node_pool && placement_profile != PlacementProfile::ExplicitSystemFallback {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("nodepool-ops-{}", input.target_cluster_name),
            resource_kind: String::from("Dedicated User/Ops AKS Node Pool (mode=User)"),
            terraform_type: String::from("azurerm_kubernetes_cluster_node_pool"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from("Keep FDAI observer off the CriticalAddonsOnly System Node Pool"),
            rollback_action: String::from("Drain and delete dedicated ops user node pool"),
        });
    } else if input.has_user_node_pool
        && input.user_node_pool_scaled_to_zero
        && placement_profile != PlacementProfile::ExplicitSystemFallback
    {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("nodepool-mincount-{}", input.target_cluster_name),
            resource_kind: String::from(
                "User/Ops Node Pool Autoscaler Floor (min_count = 1 for observer continuity)",
            ),
            terraform_type: String::from("azurerm_kubernetes_cluster_node_pool"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from(
                "User pool is scaled to zero; set min_count >= 1 so observer Deployment does not stay Pending",
            ),
            rollback_action: String::from("Restore prior min_count = 0 on user node pool"),
        });
    }

    if channel == DeploymentChannel::ManagedDeploymentHost {
        resources.push(ProvisioningResourceItem {
            resource_id: format!("host-fdai-deploy-{}", input.target_cluster_name),
            resource_kind: String::from("Managed VNet Deployment Host + Private DNS Link"),
            terraform_type: String::from("azurerm_container_group"),
            scope: ProvisioningScope::TargetSubscription,
            required: true,
            reason: String::from("No GitOps or existing VNet runner available to reach the private Kubernetes API"),
            rollback_action: String::from("Terminate managed deployment host container group"),
        });
    }

    resources
}

pub(super) fn build_draft_spec(
    input: &RuntimeClusterTopologyInput,
    auth_profile: AuthProfile,
    network_policy_mode: NetworkPolicyMode,
    placement_profile: PlacementProfile,
    rbac_profile: RbacProfile,
    workload_shape: WorkloadShape,
) -> ObserverInstallationSpec {
    let allowed_namespaces = if input.default_allowed_namespaces.is_empty() {
        vec![String::from("default")]
    } else {
        input.default_allowed_namespaces.clone()
    };
    let entra_cfg = if auth_profile == AuthProfile::EntraWorkloadIdentity {
        Some(EntraWorkloadIdentityConfig {
            tenant_id: input.target_tenant_id.clone(),
            client_id: input
                .observer_uami_client_id
                .clone()
                .unwrap_or_else(|| String::from("${azurerm_user_assigned_identity.observer.client_id}")),
            audience: String::from("api://AzureADTokenExchange"),
            issuer: input
                .oidc_issuer_url
                .clone()
                .unwrap_or_else(|| String::from("https://oidc.pending-aks-discovery.invalid/")),
        })
    } else {
        None
    };
    let mtls_cfg = if auth_profile == AuthProfile::AutoRotatedMtls {
        Some(AutoRotatedMtlsConfig {
            issuer_kind: String::from("spiffe-csi"),
            spiffe_trust_domain: String::from("fdai.internal"),
            max_ttl_seconds: 3_600,
            csi_driver_name: String::from("csi.spiffe.io"),
        })
    } else {
        None
    };
    ObserverInstallationSpec {
        target_ref: input.target_ref.clone(),
        cluster_ref: input.cluster_ref.clone(),
        namespace: input.observer_namespace.clone(),
        name: input.observer_name.clone(),
        image: input.observer_image.clone(),
        placement_profile,
        system_fallback_approved: placement_profile == PlacementProfile::ExplicitSystemFallback,
        dedicated_pool_label: if placement_profile == PlacementProfile::DedicatedOpsPool {
            Some((String::from("fdai.io/pool"), String::from("ops")))
        } else {
            None
        },
        priority_class_name: None,
        workload_shape,
        storage_class: if workload_shape == WorkloadShape::AirgappedStatefulSetPvc {
            Some(String::from("managed-csi"))
        } else {
            None
        },
        rbac_profile,
        allowed_namespaces,
        include_cluster_node_read: true,
        auth_profile,
        entra_workload_identity: entra_cfg,
        auto_rotated_mtls: mtls_cfg,
        static_secret_name: None,
        static_secret_opt_in: false,
        network_policy_mode,
        gateway_origin: input.gateway_origin.clone(),
        gateway_port: input.gateway_port,
        gateway_cidrs: input.gateway_cidrs.clone(),
        gateway_peer: None,
        gateway_fqdns: input.gateway_fqdns.clone(),
        api_port: input.api_port,
        api_cidrs: input.api_cidrs.clone(),
        dns_cidrs: input.dns_cidrs.clone(),
        cpu_request_millicores: 50,
        memory_request_mib: 64,
        cpu_limit_millicores: 200,
        memory_limit_mib: 128,
        execution_authority: false,
    }
}

pub(super) fn sanitize_hcl_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        out.insert_str(0, "r_");
    }
    out
}

/// Analyze real observed topology and return ranked deployment options for runtime/provisioning selection.
pub fn recommend_runtime_deployment_options(
    input: &RuntimeClusterTopologyInput,
) -> Result<RuntimeRecommendationResponse, &'static str> {
    validate_topology_input(input)?;

    let (exposure, exposure_reason) = decide_gateway_exposure_from_topology(input);
    let auth_profile = if input.subscription_boundary == SubscriptionBoundary::CrossTenant
        || !input.oidc_workload_identity_enabled
    {
        AuthProfile::AutoRotatedMtls
    } else {
        AuthProfile::EntraWorkloadIdentity
    };
    let network_policy_mode = if input.cni_data_plane.eq_ignore_ascii_case("cilium") {
        if input.cilium_l7_policy_enabled {
            NetworkPolicyMode::CiliumNetworkPolicy
        } else {
            NetworkPolicyMode::CiliumCidrNetworkPolicy
        }
    } else {
        NetworkPolicyMode::StandardNetworkPolicy
    };
    let placement_profile = PlacementProfile::UserOrOpsPoolPreferred;
    let rbac_profile = RbacProfile::NamespaceScopedAllowlist;
    let workload_shape = WorkloadShape::InformerDeployment;

    let mut missing_facts: Vec<String> = Vec::new();
    if network_policy_mode == NetworkPolicyMode::StandardNetworkPolicy
        && input.api_cidrs.is_empty()
    {
        missing_facts.push(String::from("api_cidrs"));
    }
    if auth_profile == AuthProfile::EntraWorkloadIdentity && input.oidc_issuer_url.is_none() {
        missing_facts.push(String::from("oidc_issuer_url"));
    }
    if input.gateway_cidrs.is_empty()
        && (network_policy_mode != NetworkPolicyMode::CiliumNetworkPolicy
            || input.gateway_fqdns.is_empty())
    {
        missing_facts.push(String::from("gateway_cidrs_or_fqdns"));
    }

    let mut warnings: Vec<String> = Vec::new();
    if input.subscription_boundary == SubscriptionBoundary::CrossTenant {
        warnings.push(String::from(
            "Cross-tenant private cluster detected: Private Link Service + Auto-Rotated mTLS selected; target-subscription resources must be applied inside the customer tenant",
        ));
    }
    if !input.has_user_node_pool || input.user_node_pool_scaled_to_zero {
        warnings.push(String::from(
            "No active User Node Pool detected: provisioning or pinning min_count>=1 on a dedicated Ops User Pool is recommended over ExplicitSystemFallback",
        ));
    }
    if !input.private_acr_available {
        warnings.push(String::from(
            "No Private ACR reported: mirroring the digest-pinned observer image into a Private ACR is included in supporting resources",
        ));
    } else if let Some(ref acr_host) = input.private_acr_login_server {
        let prefix = format!("{acr_host}/");
        if !input.observer_image.starts_with(&prefix) {
            warnings.push(format!(
                "observer_image does not originate from Private ACR '{acr_host}'; mirroring into '{acr_host}' is required to avoid ImagePullBackOff on egress-restricted private AKS"
            ));
        } else {
            warnings.push(format!(
                "The cluster's kubelet identity needs AcrPull on '{acr_host}', and its nodes must reach that registry"
            ));
        }
    }

    let draft_spec = build_draft_spec(
        input,
        auth_profile,
        network_policy_mode,
        placement_profile,
        rbac_profile,
        workload_shape,
    );

    let channel_defs = [
        (
            "opt-gitops-pull",
            1_u8,
            DeploymentChannel::GitOpsPull,
            input.gitops_available,
            if input.gitops_available {
                vec![]
            } else {
                vec![String::from("gitops_controller_not_detected")]
            },
            format!(
                "GitOps Pull ({}) - zero inbound private API access and zero standing Cluster Admin",
                input.gitops_tool.as_deref().unwrap_or("Flux v2 / Argo CD")
            ),
            vec![
                String::from("No inbound access to private kube-apiserver required"),
                String::from("Git PR provides native human approval, audit, and rollback"),
            ],
        ),
        (
            "opt-existing-vnet-runner",
            2_u8,
            DeploymentChannel::ExistingVnetRunner,
            input.existing_vnet_runner_available,
            if input.existing_vnet_runner_available {
                vec![]
            } else {
                vec![String::from("existing_vnet_runner_not_detected")]
            },
            String::from("Existing VNet Self-Hosted Runner - server-side kubectl apply from existing private CI runner"),
            vec![
                String::from("Reuses existing VNet runner without provisioning a new host"),
                String::from("Requires time-bounded Entra PIM or scoped runner RBAC"),
            ],
        ),
        (
            "opt-managed-deployment-host",
            3_u8,
            DeploymentChannel::ManagedDeploymentHost,
            true,
            vec![],
            String::from("Managed Deployment Host - provision a scoped private VNet deployment container to install observer"),
            vec![
                String::from("Works even when neither GitOps nor an existing VNet runner exists"),
                String::from("Requires provisioning a temporary or dedicated container group in target VNet"),
            ],
        ),
        (
            "opt-oneshot-run-command",
            4_u8,
            DeploymentChannel::OneShotRunCommand,
            input.run_command_policy_allowed,
            if input.run_command_policy_allowed {
                vec![]
            } else {
                vec![String::from("run_command_disabled_by_azure_policy")]
            },
            String::from("One-Shot AKS Run Command Bootstrap - break-glass bootstrap only (requires explicit approval)"),
            vec![
                String::from("Requires no VNet line-of-sight to private API server"),
                String::from("High-privilege one-shot bootstrap only; never used as runtime transport"),
            ],
        ),
    ];

    let mut recommended_id: Option<String> = None;
    let mut options: Vec<DeploymentOptionRecommendation> = Vec::with_capacity(channel_defs.len());

    for (opt_id, rank, channel, base_eligible, mut blockers, summary, tradeoffs) in channel_defs {
        for fact in &missing_facts {
            blockers.push(format!("missing_fact:{fact}"));
        }
        let eligible = base_eligible && missing_facts.is_empty();
        let supporting = build_supporting_resources(
            input,
            channel,
            exposure,
            auth_profile,
            placement_profile,
        );
        let is_rec = eligible && recommended_id.is_none();
        if is_rec {
            recommended_id = Some(String::from(opt_id));
        }
        options.push(DeploymentOptionRecommendation {
            option_id: String::from(opt_id),
            rank,
            recommended: is_rec,
            eligible,
            requires_supporting_provisioning: !supporting.is_empty(),
            channel,
            exposure,
            auth_profile,
            network_policy_mode,
            placement_profile,
            rbac_profile,
            workload_shape,
            summary,
            tradeoffs,
            blockers,
            supporting_resources: supporting,
            draft_spec: draft_spec.clone(),
        });
    }

    Ok(RuntimeRecommendationResponse {
        schema_version: String::from("1.0.0"),
        cluster_ref: input.cluster_ref.clone(),
        target_subscription_id: input.target_subscription_id.clone(),
        subscription_boundary: input.subscription_boundary,
        detected_exposure: exposure,
        exposure_reason: String::from(exposure_reason),
        recommended_option_id: recommended_id,
        options,
        missing_facts,
        warnings,
        execution_authority: false,
    })
}

pub(super) fn render_supporting_terraform_hcl(
    input: &RuntimeClusterTopologyInput,
    resources: &[ProvisioningResourceItem],
) -> String {
    if resources.is_empty() {
        return String::from(
            "# No additional Azure supporting resources required for this topology.\n",
        );
    }
    let cluster_label = sanitize_hcl_label(&input.target_cluster_name);
    let mut hcl = format!(
        "# Generated by FDAI Pure-Rust AKS Outbound Connector Planner (execution_authority=false)\n\
         # Boundary: {}\n\n\
         terraform {{\n\
           required_providers {{\n\
             azurerm = {{\n\
               source  = \"hashicorp/azurerm\"\n\
               version = \">= 4.0.0\"\n\
             }}\n\
           }}\n\
         }}\n\n\
         provider \"azurerm\" {{\n\
           alias           = \"fdai\"\n\
           subscription_id = var.fdai_subscription_id\n\
           features {{}}\n\
         }}\n\n\
         provider \"azurerm\" {{\n\
           alias           = \"target\"\n\
           subscription_id = var.target_subscription_id\n\
           features {{}}\n\
         }}\n\n\
         variable \"fdai_subscription_id\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"fdai_resource_group\" {{\n  type = string\n}}\n\n\
         variable \"fdai_location\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"fdai_pls_nat_subnet_id\" {{\n  type    = string\n  default = \"\"\n}}\n\n\
         variable \"fdai_vnet_name\" {{\n  type    = string\n  default = \"vnet-fdai\"\n}}\n\n\
         variable \"target_subscription_id\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"target_resource_group\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"target_location\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"target_subnet_id\" {{\n  type = string\n}}\n\n\
         variable \"private_dns_zone_name\" {{\n  type    = string\n  default = \"internal.fdai.local\"\n}}\n\n\
         variable \"aks_cluster_id\" {{\n  type = string\n}}\n\n\
         variable \"aks_oidc_issuer_url\" {{\n  type    = string\n  default = \"{}\"\n}}\n\n\
         variable \"aks_kubelet_object_id\" {{\n  type = string\n}}\n\n\
         variable \"fdai_gateway_lb_frontend_ip_id\" {{\n  type    = string\n  default = \"\"\n}}\n\n\
         variable \"fdai_pls_id\" {{\n  type    = string\n  default = \"\"\n}}\n\n",
        input.subscription_boundary.as_str(),
        input.fdai_subscription_id,
        input.location,
        input.target_subscription_id,
        input.target_resource_group,
        input.location,
        input.oidc_issuer_url.as_deref().unwrap_or(""),
    );

    let is_cross_tenant = input.subscription_boundary == SubscriptionBoundary::CrossTenant;

    for item in resources {
        let lbl = sanitize_hcl_label(&item.resource_id);
        let provider_alias = match item.scope {
            ProvisioningScope::FdaiSubscription => "azurerm.fdai",
            ProvisioningScope::TargetSubscription | ProvisioningScope::TargetCluster => {
                "azurerm.target"
            }
        };
        match item.terraform_type.as_str() {
            "azurerm_private_link_service" => {
                let approval_lines = if is_cross_tenant {
                    "  # CrossTenant: auto_approval_subscription_ids omitted; approve PE manually in FDAI tenant\n"
                } else {
                    "  auto_approval_subscription_ids = [var.target_subscription_id]\n  visibility_subscription_ids    = [var.target_subscription_id]\n"
                };
                hcl.push_str(&format!(
                    "resource \"azurerm_private_link_service\" \"{lbl}\" {{\n\
                     \x20 provider                       = {provider_alias}\n\
                     \x20 name                           = \"pl-fdai-gw-{cluster_label}\"\n\
                     \x20 resource_group_name            = var.fdai_resource_group\n\
                     \x20 location                       = var.fdai_location\n\
                     {approval_lines}\
                     \x20 load_balancer_frontend_ip_configuration_ids = [var.fdai_gateway_lb_frontend_ip_id]\n\
                     \x20 nat_ip_configuration {{\n\
                     \x20   name      = \"primary\"\n\
                     \x20   subnet_id = var.fdai_pls_nat_subnet_id\n\
                     \x20   primary   = true\n\
                     \x20 }}\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-connector\" }}\n\
                     }}\n\n\
                     output \"{lbl}_id\" {{\n  value = azurerm_private_link_service.{lbl}.id\n}}\n\n"
                ));
            }
            "azurerm_private_endpoint" => {
                hcl.push_str(&format!(
                    "resource \"azurerm_private_endpoint\" \"{lbl}\" {{\n\
                     \x20 provider            = {provider_alias}\n\
                     \x20 name                = \"pep-fdai-gw-{cluster_label}\"\n\
                     \x20 resource_group_name = var.target_resource_group\n\
                     \x20 location            = var.target_location\n\
                     \x20 subnet_id           = var.target_subnet_id\n\
                     \x20 private_service_connection {{\n\
                     \x20   name                           = \"psc-fdai-gw-{cluster_label}\"\n\
                     \x20   private_connection_resource_id = var.fdai_pls_id\n\
                     \x20   is_manual_connection           = true\n\
                     \x20   request_message                = \"FDAI Private AKS Outbound Observer\"\n\
                     \x20 }}\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-connector\" }}\n\
                     }}\n\n\
                     resource \"azurerm_private_dns_a_record\" \"{lbl}_dns\" {{\n\
                     \x20 provider            = {provider_alias}\n\
                     \x20 name                = \"connector-gw\"\n\
                     \x20 zone_name           = var.private_dns_zone_name\n\
                     \x20 resource_group_name = var.target_resource_group\n\
                     \x20 ttl                 = 300\n\
                     \x20 records             = [azurerm_private_endpoint.{lbl}.private_service_connection[0].private_ip_address]\n\
                     }}\n\n\
                     output \"{lbl}_private_ip\" {{\n  value = azurerm_private_endpoint.{lbl}.private_service_connection[0].private_ip_address\n}}\n\n"
                ));
            }
            "azurerm_virtual_network_peering" => {
                let (rg_expr, vnet_expr, remote_vnet_id) =
                    if item.scope == ProvisioningScope::FdaiSubscription {
                        (
                            "var.fdai_resource_group",
                            "var.fdai_vnet_name",
                            input
                                .observer_vnet_id
                                .as_deref()
                                .unwrap_or(&input.gateway_vnet_id),
                        )
                    } else {
                        (
                            "var.target_resource_group",
                            "\"vnet-target\"",
                            input.gateway_vnet_id.as_str(),
                        )
                    };
                let peer_name = if item.scope == ProvisioningScope::FdaiSubscription {
                    format!("peer-fdai-to-{cluster_label}")
                } else {
                    format!("peer-{cluster_label}-to-fdai")
                };
                hcl.push_str(&format!(
                    "resource \"azurerm_virtual_network_peering\" \"{lbl}\" {{\n\
                     \x20 provider                  = {provider_alias}\n\
                     \x20 name                      = \"{peer_name}\"\n\
                     \x20 resource_group_name       = {rg_expr}\n\
                     \x20 virtual_network_name      = {vnet_expr}\n\
                     \x20 remote_virtual_network_id = \"{remote_vnet_id}\"\n\
                     \x20 allow_virtual_network_access = true\n\
                     \x20 allow_forwarded_traffic      = false\n\
                     \x20 allow_gateway_transit        = false\n\
                     }}\n\n"
                ));
            }
            "azurerm_user_assigned_identity" => {
                hcl.push_str(&format!(
                    "resource \"azurerm_user_assigned_identity\" \"{lbl}\" {{\n\
                     \x20 provider            = {provider_alias}\n\
                     \x20 name                = \"id-fdai-obs-{cluster_label}\"\n\
                     \x20 resource_group_name = var.target_resource_group\n\
                     \x20 location            = var.target_location\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-observer\" }}\n\
                     }}\n\n\
                     resource \"azurerm_federated_identity_credential\" \"{lbl}_fic\" {{\n\
                     \x20 provider                  = {provider_alias}\n\
                     \x20 name                      = \"fic-fdai-obs-{cluster_label}\"\n\
                     \x20 user_assigned_identity_id = azurerm_user_assigned_identity.{lbl}.id\n\
                     \x20 audience                  = [\"api://AzureADTokenExchange\"]\n\
                     \x20 issuer              = var.aks_oidc_issuer_url\n\
                     \x20 subject             = \"system:serviceaccount:{}:{}\"\n\
                     }}\n\n\
                     output \"{lbl}_client_id\" {{\n  value = azurerm_user_assigned_identity.{lbl}.client_id\n}}\n\n",
                    input.observer_namespace, input.observer_name
                ));
            }
            "azurerm_container_registry" => {
                let acr_name = format!(
                    "acrfdai{}",
                    cluster_label.replace('_', "").chars().take(24).collect::<String>()
                );
                hcl.push_str(&format!(
                    "resource \"azurerm_container_registry\" \"{lbl}\" {{\n\
                     \x20 provider                      = {provider_alias}\n\
                     \x20 name                          = \"{acr_name}\"\n\
                     \x20 resource_group_name           = var.target_resource_group\n\
                     \x20 location                      = var.target_location\n\
                     \x20 sku                           = \"Premium\"\n\
                     \x20 admin_enabled                 = false\n\
                     \x20 public_network_access_enabled = false\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-observer\" }}\n\
                     }}\n\n\
                     resource \"azurerm_role_assignment\" \"{lbl}_acrpull\" {{\n\
                     \x20 provider             = {provider_alias}\n\
                     \x20 scope                = azurerm_container_registry.{lbl}.id\n\
                     \x20 role_definition_name = \"AcrPull\"\n\
                     \x20 principal_id         = var.aks_kubelet_object_id\n\
                     }}\n\n\
                     output \"{lbl}_login_server\" {{\n  value = azurerm_container_registry.{lbl}.login_server\n}}\n\n"
                ));
            }
            "azurerm_kubernetes_cluster_node_pool" => {
                if item.resource_id.starts_with("nodepool-mincount-") {
                    hcl.push_str(&format!(
                        "# Existing user pool scale-to-zero floor update ({lbl}):\n\
                         # Set min_count = 1 on the existing user node pool instead of creating a duplicate pool.\n\n"
                    ));
                } else {
                    hcl.push_str(&format!(
                        "resource \"azurerm_kubernetes_cluster_node_pool\" \"{lbl}\" {{\n\
                         \x20 provider              = {provider_alias}\n\
                         \x20 name                  = \"fdaiops\"\n\
                         \x20 kubernetes_cluster_id = var.aks_cluster_id\n\
                         \x20 vm_size               = \"Standard_D2ds_v5\"\n\
                         \x20 mode                  = \"User\"\n\
                         \x20 auto_scaling_enabled  = true\n\
                         \x20 min_count             = 1\n\
                         \x20 max_count             = 2\n\
                         \x20 os_sku                = \"AzureLinux\"\n\
                         \x20 vnet_subnet_id        = var.target_subnet_id\n\
                         \x20 node_labels           = {{ \"fdai.io/pool\" = \"ops\" }}\n\
                         \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-observer\" }}\n\
                         }}\n\n"
                    ));
                }
            }
            "azurerm_container_group" => {
                hcl.push_str(&format!(
                    "resource \"azurerm_container_group\" \"{lbl}\" {{\n\
                     \x20 provider            = {provider_alias}\n\
                     \x20 name                = \"aci-fdai-deploy-{cluster_label}\"\n\
                     \x20 resource_group_name = var.target_resource_group\n\
                     \x20 location            = var.target_location\n\
                     \x20 ip_address_type     = \"Private\"\n\
                     \x20 subnet_ids          = [var.target_subnet_id]\n\
                     \x20 os_type             = \"Linux\"\n\
                     \x20 restart_policy      = \"Never\"\n\
                     \x20 container {{\n\
                     \x20   name   = \"deployer\"\n\
                     \x20   image  = \"{}\"\n\
                     \x20   cpu    = \"0.5\"\n\
                     \x20   memory = \"0.5\"\n\
                     \x20 }}\n\
                     \x20 tags = {{ \"fdai:managed\" = \"true\", \"fdai:component\" = \"aks-outbound-deployer\" }}\n\
                     }}\n\n",
                    input.observer_image
                ));
            }
            other => {
                hcl.push_str(&format!(
                    "resource \"{other}\" \"{lbl}\" {{\n  provider = {provider_alias}\n}}\n\n"
                ));
            }
        }
    }
    hcl
}

/// Deterministic admission of a complete content-safe Kubernetes inventory snapshot.
pub fn admit_inventory_snapshot(
    enrollment: &ConnectorEnrollment,
    principal_ref: &str,
    last_generation: u64,
    last_digest: Option<&str>,
    submission: &InventorySnapshotSubmission,
    now_epoch_s: i64,
) -> Result<(u64, String, SnapshotAckReceipt), &'static str> {
    enrollment.admit(
        principal_ref,
        &submission.cluster_ref,
        "inventory.snapshot",
        now_epoch_s,
    )?;
    if submission.resources.len() > MAX_SNAPSHOT_RESOURCES {
        return Err("inventory snapshot exceeds MAX_SNAPSHOT_RESOURCES");
    }
    if submission.observed_at_epoch_s > now_epoch_s + 60 {
        return Err("future inventory snapshot timestamp rejected");
    }
    if submission.producer_revision.trim().is_empty() {
        return Err("producer_revision must be non-empty");
    }

    let mut seen_uids: BTreeSet<&str> = BTreeSet::new();
    for res in &submission.resources {
        res.validate()?;
        if !seen_uids.insert(res.resource_uid.as_str()) {
            return Err("duplicate resource_uid within inventory snapshot");
        }
        if !enrollment.allowed_namespaces.is_empty()
            && !res.namespace.is_empty()
            && !enrollment
                .allowed_namespaces
                .iter()
                .any(|ns| ns == &res.namespace)
        {
            return Err("snapshot resource namespace outside enrollment allowlist");
        }
    }

    let computed_digest = sha256_hex(&serde_json::to_vec(&submission.resources).unwrap_or_default());
    if submission.content_digest != computed_digest {
        return Err("inventory snapshot SHA-256 content_digest mismatch");
    }

    if submission.generation_sequence == last_generation && last_generation > 0 {
        if last_digest == Some(computed_digest.as_str()) {
            return Ok((
                last_generation,
                computed_digest.clone(),
                SnapshotAckReceipt {
                    status: String::from("duplicate_acknowledged"),
                    cluster_ref: submission.cluster_ref.clone(),
                    generation_sequence: last_generation,
                    accepted_resources: 0,
                    content_digest: computed_digest,
                    idempotent_duplicate: true,
                    execution_authority: false,
                },
            ));
        }
        return Err("same-generation different-content snapshot replay rejected");
    }

    if submission.generation_sequence <= last_generation {
        return Err("stale inventory snapshot generation_sequence rejected");
    }

    Ok((
        submission.generation_sequence,
        computed_digest.clone(),
        SnapshotAckReceipt {
            status: String::from("accepted"),
            cluster_ref: submission.cluster_ref.clone(),
            generation_sequence: submission.generation_sequence,
            accepted_resources: submission.resources.len(),
            content_digest: computed_digest,
            idempotent_duplicate: false,
            execution_authority: false,
        },
    ))
}

pub(super) fn compute_configured_plan_digest(plan: &ConfiguredDeploymentPlan) -> String {
    let payload = serde_json::to_vec(&json!({
        "cluster_ref": plan.cluster_ref,
        "target_subscription_id": plan.target_subscription_id,
        "subscription_boundary": plan.subscription_boundary.as_str(),
        "selected_option_id": plan.selected_option_id,
        "channel": plan.channel.as_str(),
        "exposure": plan.exposure.as_str(),
        "supporting_resources": plan.supporting_resources,
        "terraform_hcl_sha256": sha256_hex(plan.terraform_hcl_plan.as_bytes()),
        "final_spec_digest": plan.final_spec.canonical_recipe_digest_hex(),
        "observer_manifest_digest": plan.observer_bundle.manifest_digest,
        "pending_binding_fields": plan.pending_binding_fields,
        "ready_for_cluster_apply": plan.ready_for_cluster_apply,
    }))
    .unwrap_or_default();
    sha256_hex(&payload)
}

/// Independent fail-closed verifier for a serialized or stored `ConfiguredDeploymentPlan`.
pub fn verify_configured_deployment_plan(
    plan: &ConfiguredDeploymentPlan,
    topology: &RuntimeClusterTopologyInput,
) -> Result<(), &'static str> {
    validate_topology_input(topology)?;
    if plan.execution_authority || !plan.approval_required {
        return Err("configured plan must keep execution_authority=false and approval_required=true");
    }
    if plan.cluster_ref != topology.cluster_ref
        || plan.target_subscription_id != topology.target_subscription_id
        || plan.subscription_boundary != topology.subscription_boundary
    {
        return Err("configured plan target binding does not match observed topology");
    }
    let (expected_exposure, _) = decide_gateway_exposure_from_topology(topology);
    if plan.exposure != expected_exposure {
        return Err("configured plan exposure does not match observed network topology");
    }
    let expected_digest = compute_configured_plan_digest(plan);
    if plan.plan_digest != expected_digest {
        return Err("configured plan SHA-256 plan_digest mismatch (possible tampering)");
    }
    verify_rendered_bundle(&plan.observer_bundle, &plan.final_spec)?;
    if plan.ready_for_cluster_apply && !plan.pending_binding_fields.is_empty() {
        return Err("plan cannot claim ready_for_cluster_apply=true while pending_binding_fields is non-empty");
    }
    let hcl_lower = plan.terraform_hcl_plan.to_ascii_lowercase();
    for forbidden in [
        "role_definition_name = \"owner\"",
        "role_definition_name = \"contributor\"",
        "role_definition_name = \"user access administrator\"",
        "rbac cluster admin",
        "cluster admin role",
        "listkeys/action",
        "listsecrets/action",
        "runcommand/action",
        "admin_enabled                 = true",
        "admin_enabled = true",
        "client_secret",
        "password =",
        "sas_token",
        "-----begin",
    ] {
        if hcl_lower.contains(forbidden) {
            return Err("terraform_hcl_plan contains forbidden over-privileged role or hardcoded secret marker");
        }
    }
    // Also check exact casing mention for security audits
    if plan.terraform_hcl_plan.contains("RBAC Cluster Admin") {
        return Err("terraform_hcl_plan must never grant standing AKS RBAC Cluster Admin");
    }
    Ok(())
}

/// Validate the operator's runtime/provisioning choice and build a SHA-256-sealed deployment plan.
pub fn configure_runtime_deployment(
    input: &RuntimeClusterTopologyInput,
    selection: &RuntimeDeploymentSelection,
) -> Result<ConfiguredDeploymentPlan, &'static str> {
    validate_topology_input(input)?;
    if selection.cluster_ref != input.cluster_ref {
        return Err("selection cluster_ref does not match observed topology");
    }
    if selection.approved_target_subscription_id != input.target_subscription_id {
        return Err("approved_target_subscription_id must exactly match target_subscription_id");
    }

    let rec = recommend_runtime_deployment_options(input)?;
    let chosen = rec
        .options
        .iter()
        .find(|o| o.option_id == selection.selected_option_id)
        .ok_or("selected_option_id not found in current recommendations")?;
    if !chosen.eligible {
        return Err("cannot configure a policy-blocked or ineligible deployment option");
    }
    if chosen.channel == DeploymentChannel::OneShotRunCommand
        && !selection.explicit_run_command_approval
    {
        return Err("one_shot_run_command requires explicit_run_command_approval=true");
    }

    let mut final_spec = chosen.draft_spec.clone();
    if let Some(p) = selection.override_placement_profile {
        if selection.system_fallback_approved && p != PlacementProfile::ExplicitSystemFallback {
            return Err("system_fallback_approved=true requires override_placement_profile=explicit_system_fallback");
        }
        final_spec.placement_profile = p;
        final_spec.system_fallback_approved = selection.system_fallback_approved;
        if p == PlacementProfile::DedicatedOpsPool {
            final_spec.dedicated_pool_label = selection
                .override_dedicated_pool_label
                .clone()
                .or_else(|| Some((String::from("fdai.io/pool"), String::from("ops"))));
        }
    } else if selection.system_fallback_approved {
        return Err("system_fallback_approved=true requires override_placement_profile=explicit_system_fallback");
    }
    if let Some(r) = selection.override_rbac_profile {
        final_spec.rbac_profile = r;
    }
    if let Some(ref ns_list) = selection.override_allowed_namespaces {
        if final_spec.rbac_profile == RbacProfile::NamespaceScopedAllowlist && ns_list.is_empty() {
            return Err("override_allowed_namespaces cannot be empty for namespace_scoped_allowlist");
        }
        if ns_list.len() > MAX_ALLOWED_NAMESPACES {
            return Err("override_allowed_namespaces exceeds MAX_ALLOWED_NAMESPACES");
        }
        let mut dedup: Vec<String> = Vec::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for ns in ns_list {
            if seen.insert(ns.as_str()) {
                dedup.push(ns.clone());
            }
        }
        final_spec.allowed_namespaces = dedup;
    }
    if let Some(a) = selection.override_auth_profile {
        if a == AuthProfile::EntraWorkloadIdentity
            && (input.subscription_boundary == SubscriptionBoundary::CrossTenant
                || !input.oidc_workload_identity_enabled)
        {
            return Err(
                "cannot override auth_profile to entra_workload_identity on CrossTenant or OIDC-disabled cluster",
            );
        }
        final_spec.auth_profile = a;
        match a {
            AuthProfile::EntraWorkloadIdentity => {
                if final_spec.entra_workload_identity.is_none() {
                    final_spec.entra_workload_identity = Some(EntraWorkloadIdentityConfig {
                        tenant_id: input.target_tenant_id.clone(),
                        client_id: input.observer_uami_client_id.clone().unwrap_or_else(|| {
                            String::from("${azurerm_user_assigned_identity.observer.client_id}")
                        }),
                        audience: String::from("api://AzureADTokenExchange"),
                        issuer: input.oidc_issuer_url.clone().unwrap_or_else(|| {
                            String::from("https://oidc.pending-aks-discovery.invalid/")
                        }),
                    });
                }
            }
            AuthProfile::AutoRotatedMtls => {
                if final_spec.auto_rotated_mtls.is_none() {
                    final_spec.auto_rotated_mtls = Some(AutoRotatedMtlsConfig {
                        issuer_kind: String::from("spiffe-csi"),
                        spiffe_trust_domain: String::from("fdai.internal"),
                        max_ttl_seconds: 3_600,
                        csi_driver_name: String::from("csi.spiffe.io"),
                    });
                }
            }
            AuthProfile::StaticSecretMtls => {
                final_spec.static_secret_opt_in = selection.static_secret_opt_in;
                final_spec.static_secret_name = selection.static_secret_name.clone();
            }
        }
    }
    if let Some(w) = selection.override_workload_shape {
        final_spec.workload_shape = w;
        if w == WorkloadShape::AirgappedStatefulSetPvc {
            final_spec.storage_class = selection
                .override_storage_class
                .clone()
                .or_else(|| Some(String::from("managed-csi")));
        }
    }
    if let Some(np) = selection.override_network_policy_mode {
        final_spec.network_policy_mode = np;
    }

    let supporting = build_supporting_resources(
        input,
        chosen.channel,
        chosen.exposure,
        final_spec.auth_profile,
        final_spec.placement_profile,
    );
    if !supporting.is_empty() && !selection.approve_supporting_provisioning {
        return Err(
            "supporting Azure resource provisioning is required for this option; set approve_supporting_provisioning=true after review",
        );
    }

    let mut pending_binding_fields: Vec<String> = Vec::new();
    if final_spec.auth_profile == AuthProfile::EntraWorkloadIdentity
        && input.observer_uami_client_id.is_none()
    {
        pending_binding_fields.push(String::from("observer_uami_client_id"));
    }
    if !supporting.is_empty() {
        pending_binding_fields.push(String::from("supporting_terraform_apply"));
    }
    let ready_for_cluster_apply = pending_binding_fields.is_empty();

    let observer_bundle = render_observer_bundle(&final_spec)?;
    let terraform_hcl_plan = render_supporting_terraform_hcl(input, &supporting);

    let mut rollout_steps = Vec::new();
    if !supporting.is_empty() {
        rollout_steps.push(format!(
            "1. Review and apply {} supporting Azure resource(s) via Terraform plan in target/FDAI subscription(s)",
            supporting.len()
        ));
    }
    if !ready_for_cluster_apply {
        rollout_steps.push(format!(
            "1b. Bind post-provisioning outputs ({}) and re-render before cluster apply",
            pending_binding_fields.join(", ")
        ));
    }
    rollout_steps.push(format!(
        "2. Enroll observer principal ({}) on FDAI Gateway for cluster '{}'",
        final_spec.auth_profile.as_str(),
        input.cluster_ref
    ));
    rollout_steps.push(format!(
        "3. Deliver verified manifest bundle (manifest_digest={}) via '{}'",
        observer_bundle.manifest_digest,
        chosen.channel.as_str()
    ));
    rollout_steps.push(format!(
        "4. Verify independent observation via GET /v1/connector/status/{} (sequence > 0)",
        input.cluster_ref
    ));

    let mut rollback_steps = vec![format!(
        "1. Remove observer workload/RBAC/policy in namespace '{}' and revoke enrollment on FDAI Gateway",
        final_spec.namespace
    )];
    for item in &supporting {
        rollback_steps.push(format!("2. [{}] {}", item.resource_id, item.rollback_action));
    }

    let mut plan = ConfiguredDeploymentPlan {
        schema_version: String::from("1.0.0"),
        cluster_ref: input.cluster_ref.clone(),
        target_subscription_id: input.target_subscription_id.clone(),
        subscription_boundary: input.subscription_boundary,
        selected_option_id: selection.selected_option_id.clone(),
        channel: chosen.channel,
        exposure: chosen.exposure,
        supporting_resources: supporting,
        terraform_hcl_plan,
        rollout_steps,
        rollback_steps,
        final_spec,
        observer_bundle,
        pending_binding_fields,
        ready_for_cluster_apply,
        plan_digest: String::new(),
        execution_authority: false,
        approval_required: true,
    };
    plan.plan_digest = compute_configured_plan_digest(&plan);
    verify_configured_deployment_plan(&plan, input)?;
    Ok(plan)
}

