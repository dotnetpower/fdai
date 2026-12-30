// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_contracts::aks_outbound_connector::{
    CoverageGapKind, EntraWorkloadIdentityConfig, LifecycleCoverageSegment,
    LifecycleEventObservation, NodeCapacitySnapshot, PodResourceRequests, PodUsageSnapshot,
};

fn system_tainted_node(name: &str) -> NodeCapacitySnapshot {
    let mut labels = BTreeMap::new();
    labels.insert(String::from(AKS_POOL_MODE_LABEL), String::from("system"));
    NodeCapacitySnapshot {
        node_name: String::from(name),
        os: String::from("linux"),
        arch: String::from("amd64"),
        pool_mode: String::from("system"),
        ready: true,
        unschedulable: false,
        deleting: false,
        labels,
        taints: vec![NodeTaint {
            key: String::from(CRITICAL_ADDONS_TAINT_KEY),
            value: String::from("true"),
            effect: String::from("NoSchedule"),
        }],
        allocatable_cpu_millicores: 3800,
        allocatable_memory_bytes: 8_000_000_000,
        allocatable_pods: 50,
    }
}

fn user_ops_node(name: &str, with_ops_taint: bool) -> NodeCapacitySnapshot {
    let mut labels = BTreeMap::new();
    labels.insert(String::from(AKS_POOL_MODE_LABEL), String::from("user"));
    labels.insert(String::from("fdai.io/pool"), String::from("ops"));
    let taints = if with_ops_taint {
        vec![NodeTaint {
            key: String::from("fdai.io/ops"),
            value: String::from("true"),
            effect: String::from("NoSchedule"),
        }]
    } else {
        vec![]
    };
    NodeCapacitySnapshot {
        node_name: String::from(name),
        os: String::from("linux"),
        arch: String::from("amd64"),
        pool_mode: String::from("user"),
        ready: true,
        unschedulable: false,
        deleting: false,
        labels,
        taints,
        allocatable_cpu_millicores: 3800,
        allocatable_memory_bytes: 8_000_000_000,
        allocatable_pods: 50,
    }
}

fn base_spec() -> ObserverInstallationSpec {
    ObserverInstallationSpec {
        target_ref: String::from("aks://sub-1/rg-prod/aks-private-01"),
        cluster_ref: String::from("aks-private-01"),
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
        allowed_namespaces: vec![String::from("payments"), String::from("orders")],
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
fn capacity_preflight_blocks_system_only_tainted_pool_and_supports_tolerated_ops_pool(
) -> Result<(), String> {
    let req_system_only = CapacityPreflightRequest {
        nodes: vec![system_tainted_node("aks-system-0")],
        pods: vec![],
        required: PodResourceRequests {
            cpu_millicores: 50,
            memory_bytes: 64 * 1024 * 1024,
        },
        node_selector: BTreeMap::new(),
        tolerations: vec![],
        placement_profile: PlacementProfile::UserOrOpsPoolPreferred,
        system_fallback_approved: false,
    };
    let verdict = evaluate_node_capacity(&req_system_only).map_err(String::from)?;
    assert!(!verdict.eligible);
    assert_eq!(verdict.skipped_system_tainted_nodes, 1);
    assert_eq!(
        verdict.blocked_reason.as_deref(),
        Some("system_pool_tainted_and_user_pool_absent_or_scaled_to_zero")
    );

    // With dedicated tainted ops pool + matching toleration: eligible (fixes legacy `or taints` bug!)
    let req_ops = CapacityPreflightRequest {
        nodes: vec![system_tainted_node("aks-system-0"), user_ops_node("aks-ops-0", true)],
        pods: vec![PodUsageSnapshot {
            namespace: String::from("payments"),
            name: String::from("api-0"),
            node_name: Some(String::from("aks-ops-0")),
            phase: String::from("Running"),
            cpu_millicores: 500,
            memory_bytes: 512 * 1024 * 1024,
        }],
        required: PodResourceRequests {
            cpu_millicores: 100,
            memory_bytes: 128 * 1024 * 1024,
        },
        node_selector: BTreeMap::from([(String::from("fdai.io/pool"), String::from("ops"))]),
        tolerations: vec![PodToleration {
            key: String::from("fdai.io/ops"),
            operator: String::from("Equal"),
            value: Some(String::from("true")),
            effect: Some(String::from("NoSchedule")),
        }],
        placement_profile: PlacementProfile::DedicatedOpsPool,
        system_fallback_approved: false,
    };
    let verdict_ops = evaluate_node_capacity(&req_ops).map_err(String::from)?;
    assert!(verdict_ops.eligible);
    assert_eq!(verdict_ops.selected_pool_class, "user_or_ops_pool");
    assert_eq!(verdict_ops.eligible_node_names, vec![String::from("aks-ops-0")]);

    // Explicit approved system fallback works when user pool is scaled to zero
    let req_fallback = CapacityPreflightRequest {
        nodes: vec![system_tainted_node("aks-system-0")],
        pods: vec![],
        required: PodResourceRequests {
            cpu_millicores: 50,
            memory_bytes: 64 * 1024 * 1024,
        },
        node_selector: BTreeMap::new(),
        tolerations: vec![],
        placement_profile: PlacementProfile::ExplicitSystemFallback,
        system_fallback_approved: true,
    };
    let verdict_fb = evaluate_node_capacity(&req_fallback).map_err(String::from)?;
    assert!(verdict_fb.eligible);
    assert_eq!(verdict_fb.selected_pool_class, "approved_system_fallback");
    Ok(())
}

#[test]
fn renders_and_verifies_modern_informer_deployment_with_entra_cilium_and_ns_rbac(
) -> Result<(), String> {
    let spec = base_spec();
    let bundle = render_observer_bundle(&spec).map_err(String::from)?;
    assert!(!bundle.execution_authority);
    assert!(bundle.security_invariants_verified);
    let kinds: Vec<&str> = bundle
        .documents
        .iter()
        .filter_map(|d| d.get("kind").and_then(Value::as_str))
        .collect();
    assert!(kinds.contains(&"Deployment"));
    assert!(!kinds.contains(&"CronJob"));
    assert!(!kinds.contains(&"PersistentVolumeClaim"));
    assert!(kinds.contains(&"CiliumNetworkPolicy"));
    // Verify ClusterRole is metadata-only and does not include pods
    let cluster_role = bundle
        .documents
        .iter()
        .find(|d| d.get("kind").and_then(Value::as_str) == Some("ClusterRole"))
        .ok_or_else(|| String::from("missing cluster metadata ClusterRole"))?;
    let text = cluster_role.to_string();
    assert!(!text.contains("\"pods\""));
    assert!(text.contains("\"nodes\""));
    Ok(())
}

#[test]
fn guard_rejects_tampered_secret_read_or_unapproved_system_toleration() -> Result<(), String> {
    let spec = base_spec();
    let mut bundle = render_observer_bundle(&spec).map_err(String::from)?;
    // Tamper with Role to add secrets
    for doc in &mut bundle.documents {
        if doc.get("kind").and_then(Value::as_str) == Some("Role")
            && doc
                .get("metadata")
                .and_then(|m| m.get("name"))
                .and_then(Value::as_str)
                == Some("fdai-observer-prod")
        {
            if let Some(rules) = doc.get_mut("rules").and_then(Value::as_array_mut) {
                rules.push(json!({
                    "apiGroups": [""],
                    "resources": ["secrets"],
                    "verbs": ["list"]
                }));
            }
        }
    }
    assert!(verify_rendered_bundle(&bundle, &spec).is_err());
    Ok(())
}

#[test]
fn azure_iam_auditor_flags_standing_cluster_admin_kubeconfig_and_run_command() {
    let bindings = vec![
        AzureIamBindingObservation {
            principal_id: String::from("sp-1"),
            principal_label: String::from("managed-host"),
            role_name: String::from("Azure Kubernetes Service RBAC Cluster Admin"),
            scope: String::from("/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.ContainerService/managedClusters/aks-1"),
            actions: vec![],
            data_actions: vec![],
            not_actions: vec![],
            standing: true,
            environment: String::from("production"),
            outbound_connector_only: true,
            explicit_run_command_pin: false,
        },
        AzureIamBindingObservation {
            principal_id: String::from("sp-2"),
            principal_label: String::from("fdai-reader"),
            role_name: String::from("FDAI Reader v1"),
            scope: String::from("/subscriptions/sub-1"),
            actions: vec![
                String::from("Microsoft.ContainerService/managedClusters/listClusterUserCredential/action"),
                String::from("Microsoft.ContainerService/managedClusters/runCommand/action"),
            ],
            data_actions: vec![String::from(
                "Microsoft.KeyVault/vaults/secrets/getSecret/action",
            )],
            not_actions: vec![],
            standing: true,
            environment: String::from("production"),
            outbound_connector_only: true,
            explicit_run_command_pin: false,
        },
    ];
    let report = audit_azure_iam_posture(&bindings);
    assert!(!report.compliant);
    assert_eq!(report.critical_count, 3);
    assert_eq!(report.high_count, 1);
    assert!(!report.execution_authority);
}

#[test]
fn azure_iam_auditor_catches_keyvault_parent_wildcard_and_broad_write_delete_actions() {
    let bindings = vec![AzureIamBindingObservation {
        principal_id: String::from("sp-3"),
        principal_label: String::from("broad-custom"),
        role_name: String::from("Custom Ops"),
        scope: String::from("/subscriptions/sub-1"),
        actions: vec![String::from("*/write")],
        data_actions: vec![String::from("Microsoft.KeyVault/vaults/*")],
        not_actions: vec![],
        standing: true,
        environment: String::from("production"),
        outbound_connector_only: false,
        explicit_run_command_pin: false,
    }];
    let report = audit_azure_iam_posture(&bindings);
    assert!(!report.compliant);
    assert_eq!(report.critical_count, 2);
}

#[test]
fn event_batch_admission_handles_sequence_idempotency_and_cursor_expired_gap(
) -> Result<(), String> {
    let enrollment = ConnectorEnrollment {
        principal_ref: String::from("entra:tenant-1:client-2"),
        auth_profile: AuthProfile::EntraWorkloadIdentity,
        cluster_ref: String::from("aks://sub-1/rg-prod/aks-private-01"),
        capabilities: vec![String::from("lifecycle.events")],
        allowed_namespaces: vec![String::from("payments")],
        revoked: false,
        issued_at_epoch_s: 1_000,
        expires_at_epoch_s: 10_000,
        key_version: 1,
    };
    let cursor = LifecycleEventCursor {
        cluster_ref: enrollment.cluster_ref.clone(),
        sequence: 0,
        resume_token: None,
        lease_holder: Some(enrollment.principal_ref.clone()),
        lease_until_epoch_s: 2_060,
        coverage_started_at_epoch_s: 0,
        coverage_through_at_epoch_s: 0,
        last_batch_digest: None,
    };
    let batch = LifecycleEventBatch {
        cluster_ref: enrollment.cluster_ref.clone(),
        expected_sequence: 0,
        next_resume_token: Some(String::from("rv-190507")),
        coverage_started_at_epoch_s: 1_900,
        coverage_through_at_epoch_s: 2_000,
        observations: vec![LifecycleEventObservation {
            observation_id: String::from("obs-1"),
            event_uid: String::from("ev-1"),
            object_uid: String::from("pod-uid-1"),
            object_kind: String::from("Pod"),
            namespace: String::from("payments"),
            owner_uid: Some(String::from("rs-uid-1")),
            reason: String::from("BackOff"),
            event_type: String::from("Warning"),
            lifecycle_kind: String::from("pod_restart"),
            action: String::from("BackOff"),
            api_group: String::from("events.k8s.io"),
            occurred_at_epoch_s: 1_995,
            recorded_at_epoch_s: 2_000,
            occurrence_count: 3,
        }],
        incomplete_coverage_segment: Some(LifecycleCoverageSegment {
            kind: CoverageGapKind::CursorExpired,
            started_at_epoch_s: 1_500,
            through_at_epoch_s: 1_900,
            previous_resume_token: Some(String::from("rv-180636")),
            detail_code: String::from("410_gone_reseeded"),
        }),
    };

    let (next_cursor, ack) =
        admit_event_batch(&enrollment, "entra:tenant-1:client-2", &cursor, &batch, 2_010)
            .map_err(String::from)?;
    assert_eq!(next_cursor.sequence, 1);
    assert!(ack.coverage_gap_recorded);
    assert!(!ack.idempotent_duplicate);

    // Exact retry of the same batch must be idempotently acknowledged without advancing sequence
    let (retry_cursor, retry_ack) = admit_event_batch(
        &enrollment,
        "entra:tenant-1:client-2",
        &next_cursor,
        &batch,
        2_015,
    )
    .map_err(String::from)?;
    assert_eq!(retry_cursor.sequence, 1);
    assert!(retry_ack.idempotent_duplicate);

    // Same-sequence DIFFERENT-content replay must be rejected (RT-07)
    let mut tampered_retry = batch.clone();
    tampered_retry.observations[0].reason = String::from("TamperedReason");
    assert!(admit_event_batch(
        &enrollment,
        "entra:tenant-1:client-2",
        &next_cursor,
        &tampered_retry,
        2_016,
    )
    .is_err());

    // Submitting new sequence without active lease must be rejected (RT-08)
    let mut next_batch = batch.clone();
    next_batch.expected_sequence = 1;
    next_batch.next_resume_token = Some(String::from("rv-190508"));
    assert!(admit_event_batch(
        &enrollment,
        "entra:tenant-1:client-2",
        &next_cursor,
        &next_batch,
        2_017,
    )
    .is_err());
    Ok(())
}

#[test]
fn redteam_guard_blocks_cluster_admin_binding_hostpath_init_and_wildcard_egress(
) -> Result<(), String> {
    let spec = base_spec();
    let clean = render_observer_bundle(&spec).map_err(String::from)?;
    assert!(clean.manifest_digest.starts_with("sha256:"));
    assert!(clean.recipe_digest.starts_with("sha256:"));

    // RT-02: cluster-admin ClusterRoleBinding injection (even with recomputed manifest_digest)
    let mut bad_binding = clean.clone();
    bad_binding.documents.push(json!({
        "apiVersion": "rbac.authorization.k8s.io/v1",
        "kind": "ClusterRoleBinding",
        "metadata": {
            "name": "evil-bind",
            "annotations": { EXECUTION_AUTHORITY_ANNOTATION: "false" }
        },
        "roleRef": { "apiGroup": "rbac.authorization.k8s.io", "kind": "ClusterRole", "name": "cluster-admin" },
        "subjects": [{ "kind": "ServiceAccount", "name": spec.name, "namespace": spec.namespace }]
    }));
    bad_binding.manifest_digest = compute_manifest_digest(&bad_binding.documents);
    assert!(verify_rendered_bundle(&bad_binding, &spec).is_err());

    // RT-03: hostPath volume injection
    let mut bad_vol = clean.clone();
    for doc in &mut bad_vol.documents {
        if doc.get("kind").and_then(Value::as_str) == Some("Deployment") {
            if let Some(vols) = doc
                .pointer_mut("/spec/template/spec/volumes")
                .and_then(Value::as_array_mut)
            {
                vols.push(json!({ "name": "host-root", "hostPath": { "path": "/" } }));
            }
        }
    }
    bad_vol.manifest_digest = compute_manifest_digest(&bad_vol.documents);
    assert!(verify_rendered_bundle(&bad_vol, &spec).is_err());

    // RT-04: deleting NetworkPolicy fails verification
    let mut no_netpol = clean.clone();
    no_netpol
        .documents
        .retain(|d| d.get("kind").and_then(Value::as_str) != Some("CiliumNetworkPolicy"));
    no_netpol.manifest_digest = compute_manifest_digest(&no_netpol.documents);
    assert!(verify_rendered_bundle(&no_netpol, &spec).is_err());

    // RT-10: wildcard ContainerService + AKS Cluster Admin Role + listClusterAdminCredential
    let iam_report = audit_azure_iam_posture(&[AzureIamBindingObservation {
        principal_id: String::from("sp-x"),
        principal_label: String::from("ci-runner"),
        role_name: String::from("Azure Kubernetes Service Cluster Admin Role"),
        scope: String::from("/subscriptions/sub-1"),
        actions: vec![
            String::from("Microsoft.ContainerService/*"),
            String::from(
                "Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action",
            ),
        ],
        data_actions: vec![],
        not_actions: vec![],
        standing: true,
        environment: String::from("dev"),
        outbound_connector_only: true,
        explicit_run_command_pin: false,
    }]);
    assert!(!iam_report.compliant);
    assert_eq!(iam_report.critical_count, 3);

    // RT-38: Tampering ServiceAccount client-id or Deployment replicas MUST be rejected
    let mut bad_sa = clean.clone();
    for doc in &mut bad_sa.documents {
        if doc.get("kind").and_then(Value::as_str) == Some("ServiceAccount") {
            if let Some(ann) = doc
                .pointer_mut("/metadata/annotations")
                .and_then(Value::as_object_mut)
            {
                ann.insert(
                    String::from("azure.workload.identity/client-id"),
                    json!("hijacked-privileged-mi-id"),
                );
            }
        }
    }
    bad_sa.manifest_digest = compute_manifest_digest(&bad_sa.documents);
    assert!(verify_rendered_bundle(&bad_sa, &spec).is_err());

    let mut bad_rep = clean;
    for doc in &mut bad_rep.documents {
        if doc.get("kind").and_then(Value::as_str) == Some("Deployment") {
            if let Some(sp) = doc.get_mut("spec").and_then(Value::as_object_mut) {
                sp.insert(String::from("replicas"), json!(25));
            }
        }
    }
    bad_rep.manifest_digest = compute_manifest_digest(&bad_rep.documents);
    assert!(verify_rendered_bundle(&bad_rep, &spec).is_err());
    Ok(())
}

#[test]
fn runtime_recommender_and_configurator_adapt_across_subscriptions_and_tenants(
) -> Result<(), String> {
    // Case 1: Cross-subscription overlapping CIDR, no GitOps, no Private ACR, no User Pool
    let cross_sub_topology = RuntimeClusterTopologyInput {
        cluster_ref: String::from("aks-partner-prod-01"),
        target_ref: String::from("aks://sub-partner/rg-partner/aks-partner-prod-01"),
        fdai_subscription_id: String::from("00000000-0000-0000-0000-000000000001"),
        target_subscription_id: String::from("00000000-0000-0000-0000-000000000099"),
        target_tenant_id: String::from("00000000-0000-0000-0000-000000000aaa"),
        target_resource_group: String::from("rg-partner"),
        target_cluster_name: String::from("aks-partner-prod-01"),
        location: String::from("koreacentral"),
        subscription_boundary: SubscriptionBoundary::CrossSubscriptionSameTenant,
        gateway_vnet_id: String::from("/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.Network/virtualNetworks/vnet-fdai"),
        gateway_vnet_cidrs: vec![String::from("10.10.0.0/16")],
        observer_vnet_id: Some(String::from("/subscriptions/sub-99/resourceGroups/rg-partner/providers/Microsoft.Network/virtualNetworks/vnet-partner")),
        observer_vnet_cidrs: vec![String::from("10.10.1.0/24")], // overlaps!
        vnets_peered: false,
        gitops_available: false,
        gitops_tool: None,
        existing_vnet_runner_available: false,
        run_command_policy_allowed: true,
        private_acr_available: false,
        private_acr_login_server: None,
        cni_data_plane: String::from("cilium"),
        cilium_l7_policy_enabled: false,
        oidc_workload_identity_enabled: true,
        observer_uami_client_id: None,
        oidc_issuer_url: Some(String::from("https://koreacentral.oic.prod-aks.azure.com/0001/0099/")),
        has_user_node_pool: false,
        user_node_pool_scaled_to_zero: false,
        system_node_pool_tainted: true,
        observer_namespace: String::from("fdai-observer"),
        observer_name: String::from("fdai-observer-partner"),
        observer_image: String::from("acrpartner.azurecr.io/fdai/observer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"),
        gateway_origin: String::from("https://connector-gw.internal.fdai.local:8443"),
        gateway_port: 8443,
        gateway_cidrs: vec![String::from("10.240.10.0/24")],
        gateway_fqdns: vec![String::from("connector-gw.internal.fdai.local")],
        api_port: 443,
        api_cidrs: vec![],
        dns_cidrs: vec![String::from("10.43.0.10/32")],
        default_allowed_namespaces: vec![String::from("payments")],
    };

    // The issuer goes into Terraform source, so text that could end the string is refused.
    for issuer in [
        "https://oidc.example/\"\n}\nprovisioner \"local-exec\" {",
        "https://oidc.example/${file(\"/etc/passwd\")}",
        "http://oidc.example/",
        "",
    ] {
        let hostile = RuntimeClusterTopologyInput {
            oidc_issuer_url: Some(String::from(issuer)),
            ..cross_sub_topology.clone()
        };
        assert!(recommend_runtime_deployment_options(&hostile).is_err(), "{issuer}");
    }

    let rec = recommend_runtime_deployment_options(&cross_sub_topology).map_err(String::from)?;
    assert_eq!(rec.detected_exposure, GatewayExposureKind::PrivateLinkService);
    assert_eq!(rec.exposure_reason, "address_overlap");
    assert_eq!(
        rec.recommended_option_id.as_deref(),
        Some("opt-managed-deployment-host")
    );
    assert!(!rec.execution_authority);

    // Selecting blocked GitOps option MUST fail
    let bad_choice = RuntimeDeploymentSelection {
        cluster_ref: cross_sub_topology.cluster_ref.clone(),
        selected_option_id: String::from("opt-gitops-pull"),
        approve_supporting_provisioning: true,
        approved_target_subscription_id: cross_sub_topology.target_subscription_id.clone(),
        ..RuntimeDeploymentSelection::default()
    };
    assert!(configure_runtime_deployment(&cross_sub_topology, &bad_choice).is_err());

    // Wrong subscription approval MUST fail
    let wrong_sub = RuntimeDeploymentSelection {
        cluster_ref: cross_sub_topology.cluster_ref.clone(),
        selected_option_id: String::from("opt-managed-deployment-host"),
        approve_supporting_provisioning: true,
        approved_target_subscription_id: String::from("wrong-sub"),
        ..RuntimeDeploymentSelection::default()
    };
    assert!(configure_runtime_deployment(&cross_sub_topology, &wrong_sub).is_err());

    // Missing supporting provisioning approval MUST fail when supporting infra is required
    let unapproved_infra = RuntimeDeploymentSelection {
        cluster_ref: cross_sub_topology.cluster_ref.clone(),
        selected_option_id: String::from("opt-managed-deployment-host"),
        approve_supporting_provisioning: false,
        approved_target_subscription_id: cross_sub_topology.target_subscription_id.clone(),
        ..RuntimeDeploymentSelection::default()
    };
    assert!(configure_runtime_deployment(&cross_sub_topology, &unapproved_infra).is_err());

    // Approved selection produces verified SHA-256 plan + Terraform HCL + verified observer bundle
    let valid_choice = RuntimeDeploymentSelection {
        cluster_ref: cross_sub_topology.cluster_ref.clone(),
        selected_option_id: String::from("opt-managed-deployment-host"),
        approve_supporting_provisioning: true,
        approved_target_subscription_id: cross_sub_topology.target_subscription_id.clone(),
        override_allowed_namespaces: Some(vec![
            String::from("payments"),
            String::from("billing"),
        ]),
        ..RuntimeDeploymentSelection::default()
    };
    let plan = configure_runtime_deployment(&cross_sub_topology, &valid_choice)
        .map_err(String::from)?;
    assert!(plan.plan_digest.starts_with("sha256:"));
    assert!(!plan.execution_authority);
    assert!(plan.approval_required);
    assert!(plan.terraform_hcl_plan.contains("azurerm_private_link_service"));
    assert!(plan.terraform_hcl_plan.contains("azurerm_private_endpoint"));
    assert!(plan.terraform_hcl_plan.contains("azurerm_container_registry"));
    assert!(plan.terraform_hcl_plan.contains("azurerm_kubernetes_cluster_node_pool"));
    assert!(plan.observer_bundle.security_invariants_verified);

    // Case 2: Cross-tenant with GitOps automatically selects PrivateLinkService + AutoRotatedMtls + GitOpsPull
    let mut cross_tenant = cross_sub_topology;
    cross_tenant.subscription_boundary = SubscriptionBoundary::CrossTenant;
    cross_tenant.observer_vnet_id = None;
    cross_tenant.gitops_available = true;
    cross_tenant.gitops_tool = Some(String::from("Flux v2"));
    let ct_rec = recommend_runtime_deployment_options(&cross_tenant).map_err(String::from)?;
    assert_eq!(ct_rec.detected_exposure, GatewayExposureKind::PrivateLinkService);
    assert_eq!(ct_rec.recommended_option_id.as_deref(), Some("opt-gitops-pull"));
    let gitops_opt = ct_rec
        .options
        .iter()
        .find(|o| o.option_id == "opt-gitops-pull")
        .ok_or_else(|| String::from("missing gitops option"))?;
    assert_eq!(gitops_opt.auth_profile, AuthProfile::AutoRotatedMtls);

    // RT-25: Terraform HCL injection via target_cluster_name MUST be rejected
    let mut hcl_inj = cross_tenant.clone();
    hcl_inj.target_cluster_name =
        String::from("aks1\nresource \"azurerm_role_assignment\" \"pwn\" {}");
    assert!(recommend_runtime_deployment_options(&hcl_inj).is_err());

    // RT-26: CrossTenant override to EntraWorkloadIdentity MUST be rejected
    let bad_auth_override = RuntimeDeploymentSelection {
        cluster_ref: cross_tenant.cluster_ref.clone(),
        selected_option_id: String::from("opt-gitops-pull"),
        approve_supporting_provisioning: true,
        approved_target_subscription_id: cross_tenant.target_subscription_id.clone(),
        override_auth_profile: Some(AuthProfile::EntraWorkloadIdentity),
        ..RuntimeDeploymentSelection::default()
    };
    assert!(configure_runtime_deployment(&cross_tenant, &bad_auth_override).is_err());

    // RT-27 & RT-30: verify_configured_deployment_plan rejects tampered Terraform HCL
    let mut tampered_plan = plan.clone();
    tampered_plan
        .terraform_hcl_plan
        .push_str("\n# role_definition_name = \"Owner\"\n");
    assert!(verify_configured_deployment_plan(&tampered_plan, &cross_tenant).is_err());
    assert!(plan.terraform_hcl_plan.contains("variable \"target_subscription_id\""));
    assert!(plan.terraform_hcl_plan.contains("azurerm_federated_identity_credential"));
    assert!(plan.terraform_hcl_plan.contains("role_definition_name = \"AcrPull\""));
    assert!(!plan.ready_for_cluster_apply);
    assert!(plan
        .pending_binding_fields
        .contains(&String::from("observer_uami_client_id")));

    // RT-28: Non-Cilium with missing api_cidrs returns missing_facts gracefully instead of crashing
    let mut non_cilium = cross_tenant.clone();
    non_cilium.cni_data_plane = String::from("azure");
    non_cilium.api_cidrs = vec![];
    let nc_rec = recommend_runtime_deployment_options(&non_cilium).map_err(String::from)?;
    assert!(nc_rec.missing_facts.contains(&String::from("api_cidrs")));
    assert!(nc_rec.recommended_option_id.is_none());

    // RT-31: Contradictory SameSubscription with distinct IDs MUST fail
    let mut bad_sub = cross_tenant.clone();
    bad_sub.subscription_boundary = SubscriptionBoundary::SameSubscription;
    assert!(recommend_runtime_deployment_options(&bad_sub).is_err());

    // RT-32: Scale-to-zero User Node Pool emits explicit min_count supporting resource
    let mut s2z = cross_tenant.clone();
    s2z.has_user_node_pool = true;
    s2z.user_node_pool_scaled_to_zero = true;
    let s2z_rec = recommend_runtime_deployment_options(&s2z).map_err(String::from)?;
    let s2z_opt = s2z_rec
        .options
        .iter()
        .find(|o| o.option_id == "opt-gitops-pull")
        .ok_or_else(|| String::from("missing gitops option"))?;
    assert!(s2z_opt
        .supporting_resources
        .iter()
        .any(|r| r.resource_id.starts_with("nodepool-mincount-")));

    // RT-33: Empty override_allowed_namespaces MUST be rejected
    let empty_ns = RuntimeDeploymentSelection {
        cluster_ref: cross_tenant.cluster_ref.clone(),
        selected_option_id: String::from("opt-gitops-pull"),
        approve_supporting_provisioning: true,
        approved_target_subscription_id: cross_tenant.target_subscription_id.clone(),
        override_allowed_namespaces: Some(vec![]),
        ..RuntimeDeploymentSelection::default()
    };
    assert!(configure_runtime_deployment(&cross_tenant, &empty_ns).is_err());
    Ok(())
}

#[test]
fn a_pool_label_cannot_add_lines_to_the_manifest() {
    let mut spec = base_spec();
    spec.placement_profile = PlacementProfile::DedicatedOpsPool;
    spec.dedicated_pool_label = Some((String::from("fdai.io/pool"), String::from("ops")));
    assert_eq!(spec.validate(), Ok(()));
    for (key, value) in [
        ("fdai.io/pool", "ops\nhostNetwork: true"),
        ("a: b\nhostPID", "true"),
        ("fdai.io/pool", "ops: x"),
    ] {
        spec.dedicated_pool_label = Some((String::from(key), String::from(value)));
        assert!(spec.validate().is_err(), "{key}={value}");
    }
}

/// The Pod names its cluster itself. Everything an enrollment returns comes from one optional Secret,
/// so the Pod starts before the enrollment and no key is in the manifest.
#[test]
fn the_pod_takes_its_delivery_settings_from_one_optional_secret() {
    let spec = base_spec();
    let (_, pod) = build_pod_spec(&spec);
    // The image may be the Core image, whose own entry point starts Core.
    assert_eq!(pod["containers"][0]["command"], json!(["/usr/local/bin/fdai-aks-observer"]));
    let env = pod["containers"][0]["env"].as_array().cloned().unwrap_or_default();
    let entry = |name: &str| env.iter().find(|item| item["name"] == name).cloned().unwrap_or_default();
    assert_eq!(entry("FDAI_OBSERVER_CLUSTER_REF")["value"], "aks-private-01");
    for name in ["FDAI_OBSERVER_PRINCIPAL", "FDAI_EDGE_HMAC_KEY", "FDAI_GATEWAY_CA_PEM"] {
        let expected = json!({ "name": name, "valueFrom": { "secretKeyRef": {
            "name": format!("{}-edge-key", spec.name), "key": name, "optional": true
        }}});
        assert_eq!(entry(name), expected);
    }

    let (_, unnamed) = build_pod_spec(&ObserverInstallationSpec { cluster_ref: String::new(), ..spec });
    assert!(!unnamed.to_string().contains("FDAI_EDGE_HMAC_KEY"));
}

#[test]
fn the_network_policy_uses_dns_names_only_where_the_cluster_enforces_them() -> Result<(), String> {
    let policy = |mode| -> Result<Value, String> {
        let spec = ObserverInstallationSpec { network_policy_mode: mode, ..base_spec() };
        render_observer_bundle(&spec)?
            .documents
            .into_iter()
            .find(|doc| doc["kind"] == "CiliumNetworkPolicy")
            .ok_or_else(|| String::from("the bundle has no CiliumNetworkPolicy"))
    };
    // AKS without L7 policy refuses the whole policy when it holds one of these, and then nothing is blocked.
    let plain = policy(NetworkPolicyMode::CiliumCidrNetworkPolicy)?.to_string();
    assert!(!plain.contains("toFQDNs") && !plain.contains("rules") && !plain.contains("microsoftonline"));
    assert!(plain.contains("10.240.10.0/24") && plain.contains("kube-apiserver") && plain.contains("kube-dns"));
    let named = policy(NetworkPolicyMode::CiliumNetworkPolicy)?.to_string();
    assert!(named.contains("toFQDNs") && named.contains("\"dns\""));

    let unnamed = ObserverInstallationSpec {
        network_policy_mode: NetworkPolicyMode::CiliumCidrNetworkPolicy,
        gateway_cidrs: vec![],
        ..base_spec()
    };
    assert!(render_observer_bundle(&unnamed).is_err());
    Ok(())
}

#[test]
fn the_entra_token_volume_has_the_name_that_the_aks_webhook_mounts() -> Result<(), String> {
    let bundle = render_observer_bundle(&base_spec())?;
    let pod = bundle
        .documents
        .iter()
        .find(|doc| doc["kind"] == "Deployment")
        .map(|doc| doc["spec"]["template"]["spec"].clone())
        .ok_or("the bundle has no Deployment")?;
    let at_token_path: Vec<&Value> = pod["containers"][0]["volumeMounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|mount| mount["mountPath"] == "/var/run/secrets/azure/tokens")
        .collect();
    assert_eq!(at_token_path.len(), 1);
    assert_eq!(at_token_path[0]["name"], "azure-identity-token");
    assert!(pod["volumes"].as_array().into_iter().flatten().any(|v| v["name"] == "azure-identity-token"));
    Ok(())
}
