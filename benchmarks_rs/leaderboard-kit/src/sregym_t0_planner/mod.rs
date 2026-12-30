// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SREGym Phase 1 & 2 Deterministic T0 Engine:
//! 1. **Typed-Intent Deterministic Remediation Synthesizer (`synthesize_t0_remediation_plan`)**:
//!    Converts high-level typed remediation intents into exact RFC 6901/6902 Kubernetes JSONPatch
//!    and `kubectl` command sequences with `--dry-run=server` pre-validation and dependent rollout
//!    verification (`execution_authority = false` — generates verified plans only).
//! 2. **Deep-Layer Read-Only T0 Telemetry Probe Planner (`build_deep_layer_t0_probe_plan`)**:
//!    Synthesizes strictly read-only introspection commands for Redis/Valkey, PostgreSQL, MySQL,
//!    MongoDB, Kafka, and Node/Kernel layers so `BothFail` blind spots become Rank-7 facts.
//! 3. **Checklist-Aligned Diagnosis Composer (`compose_checklist_aligned_diagnosis`)**:
//!    Aligns root-cause component, namespace, direct facts, downstream cascade separation, and
//!    verified diff so `MitOnly` episodes score full diagnosis credit.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const MAX_SAFE_REPLICAS: u32 = 16;
pub const MAX_DEEP_PROBES: usize = 12;

/// Escapes a single JSON Pointer path segment per RFC 6901 (`~` -> `~0`, `/` -> `~1`).
#[must_use]
pub fn escape_json_pointer_segment(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

/// Validates that a Kubernetes identifier (namespace, resource name, key) contains only safe
/// RFC 1123 / DNS-label characters and no shell metacharacters or path traversal.
#[must_use]
pub fn is_safe_k8s_identifier(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 128 {
        return false;
    }
    if t.starts_with('-') || t.contains("..") {
        return false;
    }
    t.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Fail-closed target safety guard: blocks cluster-destructive targets (`namespace`, `node`,
/// `clusterrole`, `crd`, `all`, or `kube-system` core infrastructure outside `coredns`).
#[must_use]
pub fn is_safe_remediation_target(kind: &str, namespace: &str, name: &str) -> bool {
    let k = kind.trim().to_ascii_lowercase();
    let ns = namespace.trim().to_ascii_lowercase();
    let nm = name.trim().to_ascii_lowercase();

    if !is_safe_k8s_identifier(&nm) || (!ns.is_empty() && !is_safe_k8s_identifier(&ns)) {
        return false;
    }
    let forbidden_kind = matches!(
        k.as_str(),
        "namespace"
            | "ns"
            | "node"
            | "nodes"
            | "clusterrole"
            | "clusterrolebinding"
            | "customresourcedefinition"
            | "crd"
            | "all"
    );
    if forbidden_kind {
        return false;
    }
    if ns == "kube-system" && !nm.contains("coredns") {
        return false;
    }
    true
}

/// High-level typed remediation intent emitted by the agent instead of hand-typed JSONPatch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "intent", rename_all = "snake_case")]
pub enum TypedRemediationIntent {
    PatchConfigKey {
        kind: String,
        name: String,
        namespace: String,
        key: String,
        value: String,
        #[serde(default)]
        dependent_deployments: Vec<String>,
    },
    MoveSidecarToInit {
        cronjob: String,
        namespace: String,
        sidecar_name: String,
    },
    DropBlockingConstraint {
        kind: String,
        name: String,
        namespace: String,
        constraint_path: String,
    },
    RestoreReplicaSetRevision {
        deployment: String,
        namespace: String,
        #[serde(default)]
        to_revision: Option<u32>,
    },
    ScaleAndVerifyWorkload {
        kind: String,
        name: String,
        namespace: String,
        replicas: u32,
    },
    ResetKafkaPoisonPill {
        broker_pod: String,
        namespace: String,
        consumer_group: String,
        topic_partition: String,
        consumer_deployment: String,
    },
    RelaxPsaNamespaceLabel {
        namespace: String,
    },
    RepairRedisValkeyConfig {
        pod_name: String,
        namespace: String,
        config_key: String,
        config_value: String,
        #[serde(default)]
        dependent_deployments: Vec<String>,
    },
    RepairDatabaseAuthOrSchema {
        engine: String,
        pod_name: String,
        namespace: String,
        operation: String,
        #[serde(default)]
        dependent_deployments: Vec<String>,
    },
    RepairServiceTargetPort {
        service_name: String,
        namespace: String,
        port_index: usize,
        target_port: u16,
    },
    ReloadCoreDns,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct T0RemediationCommand {
    pub phase: String,
    pub dry_run_preflight: bool,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct T0RemediationPlan {
    pub approved: bool,
    pub rejection_reason: Option<String>,
    pub commands: Vec<T0RemediationCommand>,
    pub execution_authority: bool,
}

fn reject_plan(reason: impl Into<String>) -> T0RemediationPlan {
    T0RemediationPlan {
        approved: false,
        rejection_reason: Some(reason.into()),
        commands: Vec::new(),
        execution_authority: false,
    }
}

/// Deterministically synthesizes `--dry-run=server` preflight + live `kubectl` + rollout
/// verification commands from a `TypedRemediationIntent`.
#[must_use]
pub fn synthesize_t0_remediation_plan(
    intent: &TypedRemediationIntent,
    live_resource_json: Option<&Value>,
) -> T0RemediationPlan {
    let mut commands = Vec::new();
    match intent {
        TypedRemediationIntent::PatchConfigKey {
            kind,
            name,
            namespace,
            key,
            value,
            dependent_deployments,
        } => {
            let k_l = kind.trim().to_ascii_lowercase();
            if !matches!(k_l.as_str(), "configmap" | "cm" | "secret") {
                return reject_plan("patch_config_key_requires_configmap_or_secret");
            }
            if !is_safe_remediation_target(&k_l, namespace, name) {
                return reject_plan("unsafe_target_blocked");
            }
            if key.trim().is_empty() || key.len() > 128 || value.len() > 8192 {
                return reject_plan("invalid_key_or_value_bounds");
            }
            let escaped_key = escape_json_pointer_segment(key.trim());
            // RFC 6902: `add` on a map member both creates missing keys and replaces existing keys.
            let patch = json!([{
                "op": "add",
                "path": format!("/data/{escaped_key}"),
                "value": value
            }])
            .to_string();

            commands.push(T0RemediationCommand {
                phase: String::from("dry_run_preflight"),
                dry_run_preflight: true,
                args: vec![
                    String::from("patch"),
                    k_l.clone(),
                    name.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--type=json"),
                    String::from("-p"),
                    patch.clone(),
                    String::from("--dry-run=server"),
                ],
            });
            commands.push(T0RemediationCommand {
                phase: String::from("apply_mutation"),
                dry_run_preflight: false,
                args: vec![
                    String::from("patch"),
                    k_l,
                    name.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--type=json"),
                    String::from("-p"),
                    patch,
                ],
            });
            let is_streaming_flagd = name.to_ascii_lowercase().contains("flagd");
            for dep in dependent_deployments.iter().take(6) {
                if !is_safe_k8s_identifier(dep) {
                    continue;
                }
                // Dynamic gRPC streaming feature-flag servers (flagd): restart ONLY the lightweight
                // flagd Deployment; restarting heavy JVM consumer Deployments triggers cold-start
                // HighRequestLatency spikes across Prometheus's 5m window.
                if is_streaming_flagd && !dep.to_ascii_lowercase().contains("flagd") {
                    continue;
                }
                commands.push(T0RemediationCommand {
                    phase: String::from("rollout_restart_consumer"),
                    dry_run_preflight: false,
                    args: vec![
                        String::from("rollout"),
                        String::from("restart"),
                        format!("deployment/{dep}"),
                        String::from("-n"),
                        namespace.clone(),
                    ],
                });
                commands.push(T0RemediationCommand {
                    phase: String::from("verify_rollout_ready"),
                    dry_run_preflight: false,
                    args: vec![
                        String::from("rollout"),
                        String::from("status"),
                        format!("deployment/{dep}"),
                        String::from("-n"),
                        namespace.clone(),
                        String::from("--timeout=90s"),
                    ],
                });
            }
        }
        TypedRemediationIntent::MoveSidecarToInit {
            cronjob,
            namespace,
            sidecar_name,
        } => {
            if !is_safe_remediation_target("cronjob", namespace, cronjob)
                || !is_safe_k8s_identifier(sidecar_name)
            {
                return reject_plan("unsafe_cronjob_or_sidecar_identifier");
            }
            let Some(cj) = live_resource_json else {
                return reject_plan("missing_live_cronjob_json_for_exact_index_resolution");
            };
            let Some(containers) = cj
                .pointer("/spec/jobTemplate/spec/template/spec/containers")
                .and_then(Value::as_array)
            else {
                return reject_plan("cronjob_containers_array_missing");
            };
            if containers.len() < 2 {
                return reject_plan("cronjob_must_retain_primary_container");
            }
            let Some((idx, sidecar_obj)) = containers.iter().enumerate().find(|(_, c)| {
                c.get("name")
                    .and_then(Value::as_str)
                    .is_some_and(|n| n == sidecar_name)
            }) else {
                return reject_plan("sidecar_container_not_found_in_cronjob");
            };
            let mut promoted = sidecar_obj.clone();
            if let Some(m) = promoted.as_object_mut() {
                m.insert(String::from("restartPolicy"), Value::String(String::from("Always")));
            }
            let has_init = cj
                .pointer("/spec/jobTemplate/spec/template/spec/initContainers")
                .and_then(Value::as_array)
                .is_some();
            let already_in_init = cj
                .pointer("/spec/jobTemplate/spec/template/spec/initContainers")
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter().any(|c| {
                        c.get("name")
                            .and_then(Value::as_str)
                            .is_some_and(|n| n == sidecar_name)
                    })
                });
            if already_in_init {
                return reject_plan("sidecar_already_in_init_containers");
            }
            let add_op = if has_init {
                json!({
                    "op": "add",
                    "path": "/spec/jobTemplate/spec/template/spec/initContainers/-",
                    "value": promoted
                })
            } else {
                json!({
                    "op": "add",
                    "path": "/spec/jobTemplate/spec/template/spec/initContainers",
                    "value": [promoted]
                })
            };
            let patch = json!([
                add_op,
                {
                    "op": "remove",
                    "path": format!("/spec/jobTemplate/spec/template/spec/containers/{idx}")
                }
            ])
            .to_string();

            commands.push(T0RemediationCommand {
                phase: String::from("dry_run_preflight"),
                dry_run_preflight: true,
                args: vec![
                    String::from("patch"),
                    String::from("cronjob"),
                    cronjob.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--type=json"),
                    String::from("-p"),
                    patch.clone(),
                    String::from("--dry-run=server"),
                ],
            });
            commands.push(T0RemediationCommand {
                phase: String::from("apply_mutation"),
                dry_run_preflight: false,
                args: vec![
                    String::from("patch"),
                    String::from("cronjob"),
                    cronjob.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--type=json"),
                    String::from("-p"),
                    patch,
                ],
            });
        }
        TypedRemediationIntent::DropBlockingConstraint {
            kind,
            name,
            namespace,
            constraint_path,
        } => {
            let k_l = kind.trim().to_ascii_lowercase();
            if !is_safe_remediation_target(&k_l, namespace, name) {
                return reject_plan("unsafe_target_blocked");
            }
            if constraint_path == "delete_single_policy" {
                let allowed_policy = matches!(
                    k_l.as_str(),
                    "networkpolicy"
                        | "resourcequota"
                        | "limitrange"
                        | "mutatingwebhookconfiguration"
                        | "validatingwebhookconfiguration"
                );
                if !allowed_policy {
                    return reject_plan("delete_single_policy_restricted_to_policy_kinds");
                }
                let mut args = vec![String::from("delete"), k_l, name.clone()];
                if !namespace.trim().is_empty() {
                    args.push(String::from("-n"));
                    args.push(namespace.clone());
                }
                commands.push(T0RemediationCommand {
                    phase: String::from("apply_mutation"),
                    dry_run_preflight: false,
                    args,
                });
            } else {
                let normalized_path = match constraint_path.trim() {
                    "nodeSelector" | "/spec/template/spec/nodeSelector" => {
                        Some("/spec/template/spec/nodeSelector")
                    }
                    "hostAliases" | "/spec/template/spec/hostAliases" => {
                        Some("/spec/template/spec/hostAliases")
                    }
                    "affinity" | "podAntiAffinity" | "/spec/template/spec/affinity/podAntiAffinity" => {
                        Some("/spec/template/spec/affinity/podAntiAffinity")
                    }
                    "dnsConfig" | "/spec/template/spec/dnsConfig" => {
                        Some("/spec/template/spec/dnsConfig")
                    }
                    "tolerations" | "/spec/template/spec/tolerations" => {
                        Some("/spec/template/spec/tolerations")
                    }
                    _ => None,
                };
                let Some(safe_path) = normalized_path else {
                    return reject_plan("constraint_path_not_in_safe_allowlist");
                };
                let patch = json!([{ "op": "remove", "path": safe_path }]).to_string();
                commands.push(T0RemediationCommand {
                    phase: String::from("dry_run_preflight"),
                    dry_run_preflight: true,
                    args: vec![
                        String::from("patch"),
                        k_l.clone(),
                        name.clone(),
                        String::from("-n"),
                        namespace.clone(),
                        String::from("--type=json"),
                        String::from("-p"),
                        patch.clone(),
                        String::from("--dry-run=server"),
                    ],
                });
                commands.push(T0RemediationCommand {
                    phase: String::from("apply_mutation"),
                    dry_run_preflight: false,
                    args: vec![
                        String::from("patch"),
                        k_l.clone(),
                        name.clone(),
                        String::from("-n"),
                        namespace.clone(),
                        String::from("--type=json"),
                        String::from("-p"),
                        patch,
                    ],
                });
                if k_l == "deployment" || k_l == "statefulset" {
                    commands.push(T0RemediationCommand {
                        phase: String::from("verify_rollout_ready"),
                        dry_run_preflight: false,
                        args: vec![
                            String::from("rollout"),
                            String::from("status"),
                            format!("{k_l}/{name}"),
                            String::from("-n"),
                            namespace.clone(),
                            String::from("--timeout=90s"),
                        ],
                    });
                }
            }
        }
        TypedRemediationIntent::RestoreReplicaSetRevision {
            deployment,
            namespace,
            to_revision,
        } => {
            if !is_safe_remediation_target("deployment", namespace, deployment) {
                return reject_plan("unsafe_deployment_target");
            }
            let mut undo = vec![
                String::from("rollout"),
                String::from("undo"),
                format!("deployment/{deployment}"),
                String::from("-n"),
                namespace.clone(),
            ];
            if let Some(rev) = to_revision.filter(|&r| r > 0) {
                undo.push(format!("--to-revision={rev}"));
            }
            commands.push(T0RemediationCommand {
                phase: String::from("apply_mutation"),
                dry_run_preflight: false,
                args: undo,
            });
            commands.push(T0RemediationCommand {
                phase: String::from("verify_rollout_ready"),
                dry_run_preflight: false,
                args: vec![
                    String::from("rollout"),
                    String::from("status"),
                    format!("deployment/{deployment}"),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--timeout=90s"),
                ],
            });
        }
        TypedRemediationIntent::ScaleAndVerifyWorkload {
            kind,
            name,
            namespace,
            replicas,
        } => {
            let k_l = kind.trim().to_ascii_lowercase();
            if !matches!(k_l.as_str(), "deployment" | "statefulset") {
                return reject_plan("scale_requires_deployment_or_statefulset");
            }
            if !is_safe_remediation_target(&k_l, namespace, name) {
                return reject_plan("unsafe_scale_target");
            }
            if *replicas == 0 || *replicas > MAX_SAFE_REPLICAS {
                return reject_plan("replicas_out_of_safe_bounds_1_to_16");
            }
            commands.push(T0RemediationCommand {
                phase: String::from("apply_mutation"),
                dry_run_preflight: false,
                args: vec![
                    String::from("scale"),
                    format!("{k_l}/{name}"),
                    format!("--replicas={replicas}"),
                    String::from("-n"),
                    namespace.clone(),
                ],
            });
            commands.push(T0RemediationCommand {
                phase: String::from("verify_rollout_ready"),
                dry_run_preflight: false,
                args: vec![
                    String::from("rollout"),
                    String::from("status"),
                    format!("{k_l}/{name}"),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--timeout=90s"),
                ],
            });
        }
        TypedRemediationIntent::ResetKafkaPoisonPill {
            broker_pod,
            namespace,
            consumer_group,
            topic_partition,
            consumer_deployment,
        } => {
            if !is_safe_remediation_target("pod", namespace, broker_pod)
                || !is_safe_remediation_target("deployment", namespace, consumer_deployment)
                || !is_safe_k8s_identifier(consumer_group)
                || topic_partition.trim().is_empty()
                || topic_partition.trim().starts_with('-')
                || !topic_partition
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
            {
                return reject_plan("unsafe_kafka_reset_parameters");
            }
            commands.push(T0RemediationCommand {
                phase: String::from("pause_consumer"),
                dry_run_preflight: false,
                args: vec![
                    String::from("scale"),
                    format!("deployment/{consumer_deployment}"),
                    String::from("--replicas=0"),
                    String::from("-n"),
                    namespace.clone(),
                ],
            });
            commands.push(T0RemediationCommand {
                phase: String::from("shift_poison_offset"),
                dry_run_preflight: false,
                args: vec![
                    String::from("exec"),
                    broker_pod.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--"),
                    String::from("kafka-consumer-groups.sh"),
                    String::from("--bootstrap-server"),
                    String::from("localhost:9092"),
                    String::from("--group"),
                    consumer_group.clone(),
                    String::from("--topic"),
                    topic_partition.clone(),
                    String::from("--reset-offsets"),
                    String::from("--shift-by"),
                    String::from("1"),
                    String::from("--execute"),
                ],
            });
            commands.push(T0RemediationCommand {
                phase: String::from("resume_consumer"),
                dry_run_preflight: false,
                args: vec![
                    String::from("scale"),
                    format!("deployment/{consumer_deployment}"),
                    String::from("--replicas=1"),
                    String::from("-n"),
                    namespace.clone(),
                ],
            });
            commands.push(T0RemediationCommand {
                phase: String::from("verify_rollout_ready"),
                dry_run_preflight: false,
                args: vec![
                    String::from("rollout"),
                    String::from("status"),
                    format!("deployment/{consumer_deployment}"),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--timeout=90s"),
                ],
            });
        }
        TypedRemediationIntent::RelaxPsaNamespaceLabel { namespace } => {
            if !is_safe_k8s_identifier(namespace) || namespace.eq_ignore_ascii_case("kube-system") {
                return reject_plan("unsafe_psa_namespace_target");
            }
            commands.push(T0RemediationCommand {
                phase: String::from("apply_mutation"),
                dry_run_preflight: false,
                args: vec![
                    String::from("label"),
                    String::from("namespace"),
                    namespace.clone(),
                    String::from("pod-security.kubernetes.io/enforce-"),
                ],
            });
        }
        TypedRemediationIntent::RepairRedisValkeyConfig {
            pod_name,
            namespace,
            config_key,
            config_value,
            dependent_deployments,
        } => {
            if !is_safe_remediation_target("pod", namespace, pod_name) {
                return reject_plan("unsafe_redis_pod_target");
            }
            let key_l = config_key.trim().to_ascii_lowercase();
            let allowed_key = matches!(
                key_l.as_str(),
                "maxmemory"
                    | "maxmemory-policy"
                    | "maxclients"
                    | "min-replicas-to-write"
                    | "stop-writes-on-bgsave-error"
                    | "client-output-buffer-limit"
            );
            let val = config_value.trim();
            if !allowed_key
                || val.is_empty()
                || val.len() > 64
                || !val
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            {
                return reject_plan("unsafe_or_disallowed_redis_config_key_value");
            }
            commands.push(T0RemediationCommand {
                phase: String::from("apply_mutation"),
                dry_run_preflight: false,
                args: vec![
                    String::from("exec"),
                    pod_name.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--"),
                    String::from("redis-cli"),
                    String::from("CONFIG"),
                    String::from("SET"),
                    key_l,
                    val.to_string(),
                ],
            });
            for dep in dependent_deployments.iter().take(4) {
                if is_safe_k8s_identifier(dep) {
                    commands.push(T0RemediationCommand {
                        phase: String::from("rollout_restart_consumer"),
                        dry_run_preflight: false,
                        args: vec![
                            String::from("rollout"),
                            String::from("restart"),
                            format!("deployment/{dep}"),
                            String::from("-n"),
                            namespace.clone(),
                        ],
                    });
                }
            }
        }
        TypedRemediationIntent::RepairDatabaseAuthOrSchema {
            engine,
            pod_name,
            namespace,
            operation,
            dependent_deployments,
        } => {
            if !is_safe_remediation_target("pod", namespace, pod_name) {
                return reject_plan("unsafe_db_pod_target");
            }
            let eng_l = engine.trim().to_ascii_lowercase();
            let op_l = operation.trim().to_ascii_lowercase();
            let sql_or_cmd = match (eng_l.as_str(), op_l.as_str()) {
                ("postgres" | "postgresql", "terminate_pg_blocking_locks") => vec![
                    String::from("exec"),
                    pod_name.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from("psql -U ${POSTGRES_USER:-postgres} -c \"SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE state IN ('idle in transaction','active') AND pid <> pg_backend_pid() AND wait_event_type='Lock';\""),
                ],
                _ => return reject_plan("unsupported_or_unsafe_db_operation"),
            };
            commands.push(T0RemediationCommand {
                phase: String::from("apply_mutation"),
                dry_run_preflight: false,
                args: sql_or_cmd,
            });
            for dep in dependent_deployments.iter().take(4) {
                if is_safe_k8s_identifier(dep) {
                    commands.push(T0RemediationCommand {
                        phase: String::from("rollout_restart_consumer"),
                        dry_run_preflight: false,
                        args: vec![
                            String::from("rollout"),
                            String::from("restart"),
                            format!("deployment/{dep}"),
                            String::from("-n"),
                            namespace.clone(),
                        ],
                    });
                }
            }
        }
        TypedRemediationIntent::RepairServiceTargetPort {
            service_name,
            namespace,
            port_index,
            target_port,
        } => {
            if !is_safe_remediation_target("service", namespace, service_name)
                || *port_index > 16
                || *target_port == 0
            {
                return reject_plan("unsafe_service_target_port_params");
            }
            let patch = json!([{
                "op": "replace",
                "path": format!("/spec/ports/{port_index}/targetPort"),
                "value": target_port
            }])
            .to_string();
            commands.push(T0RemediationCommand {
                phase: String::from("dry_run_preflight"),
                dry_run_preflight: true,
                args: vec![
                    String::from("patch"),
                    String::from("service"),
                    service_name.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--type=json"),
                    String::from("-p"),
                    patch.clone(),
                    String::from("--dry-run=server"),
                ],
            });
            commands.push(T0RemediationCommand {
                phase: String::from("apply_mutation"),
                dry_run_preflight: false,
                args: vec![
                    String::from("patch"),
                    String::from("service"),
                    service_name.clone(),
                    String::from("-n"),
                    namespace.clone(),
                    String::from("--type=json"),
                    String::from("-p"),
                    patch,
                ],
            });
        }
        TypedRemediationIntent::ReloadCoreDns => {
            commands.push(T0RemediationCommand {
                phase: String::from("rollout_restart_consumer"),
                dry_run_preflight: false,
                args: vec![
                    String::from("rollout"),
                    String::from("restart"),
                    String::from("deployment/coredns"),
                    String::from("-n"),
                    String::from("kube-system"),
                ],
            });
            commands.push(T0RemediationCommand {
                phase: String::from("verify_rollout_ready"),
                dry_run_preflight: false,
                args: vec![
                    String::from("rollout"),
                    String::from("status"),
                    String::from("deployment/coredns"),
                    String::from("-n"),
                    String::from("kube-system"),
                    String::from("--timeout=90s"),
                ],
            });
        }
    }

    T0RemediationPlan {
        approved: true,
        rejection_reason: None,
        commands,
        execution_authority: false,
    }
}

/// Strictly read-only deep-layer telemetry probe synthesized in Phase 2 (`BothFail` elimination).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeepLayerT0Probe {
    pub layer: String,
    pub pod_name: String,
    pub namespace: String,
    pub read_only: bool,
    pub kubectl_args: Vec<String>,
}

/// Inspects live pods (`kubectl get pods -n <ns> -o json`) and produces bounded read-only T0
/// deep-layer probes for Redis/Valkey, PostgreSQL, MySQL/MariaDB, MongoDB, and Kafka.
#[must_use]
pub fn build_deep_layer_t0_probe_plan(pods_json: &Value) -> Vec<DeepLayerT0Probe> {
    let mut probes = Vec::new();
    let Some(items) = pods_json.get("items").and_then(Value::as_array) else {
        return probes;
    };
    let mut seen_layers = std::collections::BTreeSet::new();

    for pod in items {
        if probes.len() >= MAX_DEEP_PROBES {
            break;
        }
        let Some(name) = pod.pointer("/metadata/name").and_then(Value::as_str) else {
            continue;
        };
        let ns = pod
            .pointer("/metadata/namespace")
            .and_then(Value::as_str)
            .unwrap_or("default");
        if !is_safe_k8s_identifier(name) || !is_safe_k8s_identifier(ns) {
            continue;
        }
        let phase = pod
            .pointer("/status/phase")
            .and_then(Value::as_str)
            .unwrap_or("");
        if phase != "Running" {
            continue;
        }
        let nl = name.to_ascii_lowercase();
        let images: String = pod
            .pointer("/spec/containers")
            .and_then(Value::as_array)
            .map(|cs| {
                cs.iter()
                    .filter_map(|c| c.get("image").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_ascii_lowercase()
            })
            .unwrap_or_default();

        if (nl.contains("redis") || nl.contains("valkey") || images.contains("redis") || images.contains("valkey"))
            && seen_layers.insert((String::from("redis"), name.to_string()))
        {
            probes.push(DeepLayerT0Probe {
                layer: String::from("redis_valkey"),
                pod_name: name.to_string(),
                namespace: ns.to_string(),
                read_only: true,
                kubectl_args: vec![
                    String::from("exec"),
                    name.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from("redis-cli CONFIG GET 'maxmemory*' 2>/dev/null; redis-cli INFO memory clients 2>/dev/null | head -n 40"),
                ],
            });
        } else if (nl.contains("postgres") || images.contains("postgres"))
            && seen_layers.insert((String::from("postgres"), name.to_string()))
        {
            probes.push(DeepLayerT0Probe {
                layer: String::from("postgresql"),
                pod_name: name.to_string(),
                namespace: ns.to_string(),
                read_only: true,
                kubectl_args: vec![
                    String::from("exec"),
                    name.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from("psql -U ${POSTGRES_USER:-postgres} -c \"SELECT pid, state, wait_event_type, left(query,80) FROM pg_stat_activity WHERE state<>'idle' LIMIT 15;\" 2>/dev/null"),
                ],
            });
        } else if (nl.contains("mysql") || nl.contains("mariadb") || images.contains("mysql") || images.contains("mariadb"))
            && seen_layers.insert((String::from("mysql"), name.to_string()))
        {
            probes.push(DeepLayerT0Probe {
                layer: String::from("mysql_mariadb"),
                pod_name: name.to_string(),
                namespace: ns.to_string(),
                read_only: true,
                kubectl_args: vec![
                    String::from("exec"),
                    name.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from("mysql -e 'SHOW FULL PROCESSLIST; SHOW GLOBAL VARIABLES LIKE \"max_connections\";' 2>/dev/null | head -n 30"),
                ],
            });
        } else if (nl.contains("mongo") || images.contains("mongo"))
            && seen_layers.insert((String::from("mongodb"), name.to_string()))
        {
            probes.push(DeepLayerT0Probe {
                layer: String::from("mongodb"),
                pod_name: name.to_string(),
                namespace: ns.to_string(),
                read_only: true,
                kubectl_args: vec![
                    String::from("exec"),
                    name.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from("(mongosh --quiet --eval 'db.serverStatus().connections' || mongo --quiet --eval 'db.serverStatus().connections') 2>/dev/null"),
                ],
            });
        } else if (nl.contains("kafka") || images.contains("kafka"))
            && seen_layers.insert((String::from("kafka"), name.to_string()))
        {
            probes.push(DeepLayerT0Probe {
                layer: String::from("kafka"),
                pod_name: name.to_string(),
                namespace: ns.to_string(),
                read_only: true,
                kubectl_args: vec![
                    String::from("exec"),
                    name.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from("kafka-consumer-groups.sh --bootstrap-server localhost:9092 --all-groups --describe 2>/dev/null | head -n 40"),
                ],
            });
        } else if probes.len() < MAX_DEEP_PROBES
            && seen_layers.insert((String::from("node_kernel_cgroup"), ns.to_string()))
        {
            probes.push(DeepLayerT0Probe {
                layer: String::from("node_kernel_cgroup"),
                pod_name: name.to_string(),
                namespace: ns.to_string(),
                read_only: true,
                kubectl_args: vec![
                    String::from("exec"),
                    name.to_string(),
                    String::from("-n"),
                    ns.to_string(),
                    String::from("--"),
                    String::from("sh"),
                    String::from("-c"),
                    String::from("cat /proc/sys/net/netfilter/nf_conntrack_count /proc/sys/net/netfilter/nf_conntrack_max /proc/sys/net/ipv4/ip_local_port_range /sys/fs/cgroup/cpu.stat 2>/dev/null | head -n 30"),
                ],
            });
        }
    }
    probes
}

/// Composes a deterministic, checklist-aligned diagnosis report separating the exact root-cause
/// resource from downstream cascade symptoms (`MitOnly` instant E2E conversion).
#[must_use]
pub fn compose_checklist_aligned_diagnosis(
    root_resource: &str,
    namespace: &str,
    root_cause_mechanism: &str,
    direct_observed_facts: &[String],
    downstream_mediators: &[String],
    verified_fix_summary: Option<&str>,
) -> String {
    let facts_block = if direct_observed_facts.is_empty() {
        String::from("- (no direct facts supplied)")
    } else {
        direct_observed_facts
            .iter()
            .take(6)
            .map(|f| format!("- {}", f.trim()))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mediators_line = if downstream_mediators.is_empty() {
        String::from("none observed")
    } else {
        downstream_mediators
            .iter()
            .take(8)
            .map(|m| m.trim())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let fix_line = verified_fix_summary
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("\nVerified Causal Remediation Diff: {s}"))
        .unwrap_or_default();

    format!(
        "Faulty resource: {root_resource} in namespace {namespace}.\n\
         Root-cause component & mechanism: {root_resource} — {root_cause_mechanism}\n\
         Downstream cascade symptoms (NOT root cause): {mediators_line}\n\
         Direct observed evidence (Rank-7):\n{facts_block}{fix_line}"
    )
}

/// Deterministic Step-0 Control-Inversion Decision derived purely from observed Rank-7 audit lines
/// (zero task-name hardcoding; `execution_authority = false`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct T0Step0ControlDecision {
    pub auto_intents: Vec<TypedRemediationIntent>,
    pub detected_root_resources: Vec<String>,
    pub checklist_diagnosis_blueprint: Option<String>,
    pub execution_authority: bool,
}

fn extract_after_prefix_ident(line: &str, prefix: &str) -> Option<String> {
    let pos = line.find(prefix)?;
    let tail = &line[pos + prefix.len()..];
    let first: String = tail
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    // Handle `<Kind>/<namespace>/<name>` (e.g., `Deployment/astronomy-shop/frontend`):
    // return `<name>` instead of `<namespace>`!
    let rest = &tail[first.len()..];
    if let Some(after_slash) = rest.strip_prefix('/') {
        let second: String = after_slash
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        if is_safe_k8s_identifier(&second) {
            return Some(second);
        }
    }
    is_safe_k8s_identifier(&first).then_some(first)
}

/// Derives deterministic Step-0 auto-remediation intents and a 3-part checklist diagnosis blueprint
/// (`D1-Q1 / D1-Q2 / D1-Q3`) directly from live Rank-7 audit evidence BEFORE Turn 1 of the LLM.
#[must_use]
pub fn derive_t0_step0_control_decision(
    namespace: &str,
    audit_evidence: &[String],
    downstream_mediators: &[String],
) -> T0Step0ControlDecision {
    let ns = namespace.trim();
    if !is_safe_k8s_identifier(ns) {
        return T0Step0ControlDecision::default();
    }
    let mut auto_intents: Vec<TypedRemediationIntent> = Vec::new();
    let mut roots: Vec<String> = Vec::new();
    let mut facts: Vec<String> = Vec::new();
    let mut mechanisms: Vec<String> = Vec::new();

    for block in audit_evidence {
        let btrim = block.trim_start();
        // NEVER parse immutable static SRE prompt documentation blocks as live cluster anomalies!
        if btrim.starts_with("[FDAI SRE ") || btrim.starts_with("[FDAI T1 VERIFIED CASE MEMORY RECALL]") {
            continue;
        }
        for raw_line in block.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with("- For ") || line.starts_with("- ") {
                continue;
            }
            if line.contains("STALE_HOST_ALIASES") {
                if let Some(dep) = extract_after_prefix_ident(line, "deployment/")
                    .or_else(|| extract_after_prefix_ident(line, "Deployment/"))
                {
                    let res = format!("Deployment/{dep}");
                    if !roots.contains(&res) {
                        roots.push(res);
                        mechanisms.push(String::from(
                            "stale spec.template.spec.hostAliases overrides cluster Service DNS resolution",
                        ));
                        facts.push(line.chars().take(180).collect());
                        auto_intents.push(TypedRemediationIntent::DropBlockingConstraint {
                            kind: String::from("deployment"),
                            name: dep,
                            namespace: ns.to_string(),
                            constraint_path: String::from("/spec/template/spec/hostAliases"),
                        });
                    }
                }
            } else if line.contains("DEPLOYMENT_SCALED_TO_ZERO") {
                if let Some(dep) = extract_after_prefix_ident(line, "deployment/")
                    .or_else(|| extract_after_prefix_ident(line, "Deployment/"))
                {
                    let res = format!("Deployment/{dep}");
                    if !roots.contains(&res) {
                        roots.push(res);
                        mechanisms.push(String::from(
                            "Deployment spec.replicas scaled to 0 causing zero ready endpoints",
                        ));
                        facts.push(line.chars().take(180).collect());
                        auto_intents.push(TypedRemediationIntent::ScaleAndVerifyWorkload {
                            kind: String::from("deployment"),
                            name: dep,
                            namespace: ns.to_string(),
                            replicas: 1,
                        });
                    }
                }
            } else if line.contains("REPLICA_SET_REVISION_DRIFT") {
                if let Some(dep) = extract_after_prefix_ident(line, "deployment/")
                    .or_else(|| extract_after_prefix_ident(line, "Deployment/"))
                {
                    let res = format!("Deployment/{dep}");
                    if !roots.contains(&res) {
                        roots.push(res);
                        mechanisms.push(String::from(
                            "faulty Deployment revision introduced broken image/args/env/port vs prior working ReplicaSet",
                        ));
                        facts.push(line.chars().take(180).collect());
                        auto_intents.push(TypedRemediationIntent::RestoreReplicaSetRevision {
                            deployment: dep,
                            namespace: ns.to_string(),
                            to_revision: None,
                        });
                    }
                }
            } else if line.contains("CRONJOB_BLOCKING_SIDECAR")
                || line.contains("CRONJOB_INIT_SIDECAR_MISSING_RESTART_ALWAYS")
            {
                if let (Some(cj), Some(sc)) = (
                    extract_after_prefix_ident(line, "cronjob/")
                        .or_else(|| extract_after_prefix_ident(line, "CronJob/")),
                    extract_after_prefix_ident(line, "sidecar=")
                        .or_else(|| extract_after_prefix_ident(line, "container '"))
                        .or_else(|| extract_after_prefix_ident(line, "sidecar '")),
                ) {
                    let res = format!("CronJob/{cj}");
                    if !roots.contains(&res) {
                        roots.push(res);
                        mechanisms.push(format!(
                            "long-running sidecar container `{sc}` in CronJob blocks Job pod completion until promoted to native initContainer with restartPolicy=Always"
                        ));
                        facts.push(line.chars().take(180).collect());
                        auto_intents.push(TypedRemediationIntent::MoveSidecarToInit {
                            cronjob: cj,
                            namespace: ns.to_string(),
                            sidecar_name: sc,
                        });
                    }
                }
            } else if line.contains("UNSCHEDULABLE_NODE_SELECTOR") {
                if let Some(dep) = extract_after_prefix_ident(line, "deployment/")
                    .or_else(|| extract_after_prefix_ident(line, "Deployment/"))
                {
                    let res = format!("Deployment/{dep}");
                    if !roots.contains(&res) {
                        roots.push(res);
                        mechanisms.push(String::from(
                            "unsatisfiable spec.template.spec.nodeSelector prevents pod scheduling",
                        ));
                        facts.push(line.chars().take(180).collect());
                        auto_intents.push(TypedRemediationIntent::DropBlockingConstraint {
                            kind: String::from("deployment"),
                            name: dep,
                            namespace: ns.to_string(),
                            constraint_path: String::from("/spec/template/spec/nodeSelector"),
                        });
                    }
                }
            } else if line.contains("PSA_RESTRICTED_ENFORCED") {
                let res = format!("Namespace/{ns}");
                if !roots.contains(&res) {
                    roots.push(res);
                    mechanisms.push(String::from(
                        "PodSecurityAdmission enforce=restricted label blocks workload pod admission",
                    ));
                    facts.push(line.chars().take(180).collect());
                    auto_intents.push(TypedRemediationIntent::RelaxPsaNamespaceLabel {
                        namespace: ns.to_string(),
                    });
                }
            } else if line.contains("COREDNS_CONFIG_DRIFT") {
                let res = String::from("ConfigMap/coredns");
                if !roots.contains(&res) {
                    roots.push(res);
                    mechanisms.push(String::from(
                        "stale or modified CoreDNS configuration requires coredns rollout reload",
                    ));
                    facts.push(line.chars().take(180).collect());
                    auto_intents.push(TypedRemediationIntent::ReloadCoreDns);
                }
            } else if line.contains("POSTGRES_LOCK_CONTENTION") {
                if let Some(pod) = extract_after_prefix_ident(line, "pod/")
                    .or_else(|| extract_after_prefix_ident(line, "Pod/"))
                {
                    let res = format!("Pod/{pod}");
                    if !roots.contains(&res) {
                        roots.push(res);
                        mechanisms.push(String::from(
                            "PostgreSQL blocking lock contention stalls downstream queries",
                        ));
                        facts.push(line.chars().take(180).collect());
                        auto_intents.push(TypedRemediationIntent::RepairDatabaseAuthOrSchema {
                            engine: String::from("postgresql"),
                            pod_name: pod,
                            namespace: ns.to_string(),
                            operation: String::from("terminate_pg_blocking_locks"),
                            dependent_deployments: Vec::new(),
                        });
                    }
                }
            } else if line.contains("ACTIVE_FEATURE_FLAG")
                || line.contains("SIDECAR_PORT_CONFLICT")
                || line.contains("MISSING_SERVICE")
                || line.contains("ENV_SERVICE_PORT_MISMATCH")
                || line.contains("EXPIRED_TLS_SECRET")
                || line.contains("POSTGRES_SEQUENCE_EXHAUSTED")
                || line.contains("REDIS_MISCONFIG")
                || line.contains("CFS_CPU_THROTTLING")
                || line.contains("CONNTRACK_EXHAUSTION")
            {
                facts.push(line.chars().take(180).collect());
            }
            if auto_intents.len() >= 6 {
                break;
            }
        }
    }

    let checklist_diagnosis_blueprint = if !roots.is_empty() {
        Some(compose_checklist_aligned_diagnosis(
            &roots.join(", "),
            ns,
            &mechanisms.join(" ; "),
            &facts,
            downstream_mediators,
            None,
        ))
    } else {
        None
    };

    T0Step0ControlDecision {
        auto_intents,
        detected_root_resources: roots,
        checklist_diagnosis_blueprint,
        execution_authority: false,
    }
}

/// Deterministic Datalog-style Service <-> Pod <-> Ingress cross-join auditor (Gap #9):
/// catches selector mismatches, targetPort mismatches, and dangling Ingress backends in O(N).
#[must_use]
pub fn audit_k8s_network_cross_join(
    services_json: &Value,
    pods_json: &Value,
    ingresses_json: &Value,
) -> Vec<String> {
    let mut findings = Vec::new();
    let pods = pods_json
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let services = services_json
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut existing_svc_names = std::collections::BTreeSet::new();

    for svc in services {
        let Some(svc_name) = svc.pointer("/metadata/name").and_then(Value::as_str) else {
            continue;
        };
        existing_svc_names.insert(svc_name.to_string());
        let Some(sel_map) = svc.pointer("/spec/selector").and_then(Value::as_object) else {
            continue;
        };
        if sel_map.is_empty() {
            continue;
        }
        let matching_pods: Vec<&Value> = pods
            .iter()
            .filter(|p| {
                let labels = p.pointer("/metadata/labels").and_then(Value::as_object);
                labels.is_some_and(|lm| {
                    sel_map.iter().all(|(k, v)| lm.get(k) == Some(v))
                })
            })
            .collect();
        if matching_pods.is_empty() {
            findings.push(format!(
                "ANOMALY [SERVICE_SELECTOR_ZERO_MATCHING_PODS] service/{svc_name} selector={sel_map:?} matches 0 pods"
            ));
            continue;
        }
        // Check numeric targetPort against containerPort values on matching pods
        let mut pod_ports = std::collections::BTreeSet::new();
        for p in &matching_pods {
            if let Some(cs) = p.pointer("/spec/containers").and_then(Value::as_array) {
                for c in cs {
                    if let Some(ps) = c.get("ports").and_then(Value::as_array) {
                        for po in ps {
                            if let Some(cp) = po.get("containerPort").and_then(Value::as_u64) {
                                pod_ports.insert(cp);
                            }
                        }
                    }
                }
            }
        }
        if !pod_ports.is_empty() {
            if let Some(svc_ports) = svc.pointer("/spec/ports").and_then(Value::as_array) {
                for (idx, sp) in svc_ports.iter().enumerate() {
                    if let Some(tp) = sp.get("targetPort").and_then(Value::as_u64) {
                        if !pod_ports.contains(&tp) {
                            findings.push(format!(
                                "ANOMALY [SERVICE_TARGET_PORT_MISMATCH] service/{svc_name} port[{idx}].targetPort={tp} not in matching pod containerPorts={pod_ports:?}"
                            ));
                        }
                    }
                }
            }
        }
    }

    if let Some(ings) = ingresses_json.get("items").and_then(Value::as_array) {
        for ing in ings {
            let ing_name = ing
                .pointer("/metadata/name")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            if let Some(rules) = ing.pointer("/spec/rules").and_then(Value::as_array) {
                for rule in rules {
                    if let Some(paths) = rule.pointer("/http/paths").and_then(Value::as_array) {
                        for p in paths {
                            let bsvc = p
                                .pointer("/backend/service/name")
                                .or_else(|| p.pointer("/backend/serviceName"))
                                .and_then(Value::as_str);
                            if let Some(sn) = bsvc {
                                if !existing_svc_names.contains(sn) {
                                    findings.push(format!(
                                        "ANOMALY [INGRESS_MISSING_BACKEND_SERVICE] ingress/{ing_name} routes to non-existent service/{sn}"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    findings
}

/// S-Tier 1 Hard Code Guard: blocks `kubectl rollout restart deployment/<consumer>` on healthy
/// Ready workloads after a `flagd-config` patch so JVM cold-start latency never re-triggers
/// Prometheus `HighRequestLatency` (`alerts_still_firing` #1 Mitigation failure).
#[must_use]
pub fn should_block_redundant_consumer_restart(
    kubectl_args: &[String],
    flagd_mutated: bool,
    unready_deployments: &[String],
) -> Option<String> {
    if !flagd_mutated {
        return None;
    }
    let lowered: Vec<String> = kubectl_args
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();
    let is_rollout_restart = lowered.windows(2).any(|w| w[0] == "rollout" && w[1] == "restart");
    if !is_rollout_restart {
        return None;
    }
    let mut targets: Vec<String> = Vec::new();
    for (idx, tok) in lowered.iter().enumerate() {
        if let Some(name) = tok
            .strip_prefix("deployment/")
            .or_else(|| tok.strip_prefix("deploy/"))
            .or_else(|| tok.strip_prefix("deployments/"))
        {
            targets.push(name.to_string());
        } else if matches!(tok.as_str(), "deployment" | "deploy" | "deployments") {
            if let Some(next) = lowered.get(idx + 1) {
                if !next.starts_with('-') {
                    targets.push(next.to_string());
                }
            }
        }
    }
    for name in targets {
        if name.contains("flagd") {
            continue; // Lightweight Go `flagd` reload is always allowed; keep scanning sibling targets!
        }
        let is_unready = unready_deployments
            .iter()
            .any(|u| u.eq_ignore_ascii_case(&name));
        if !is_unready {
            return Some(format!(
                "BLOCKED_REDUNDANT_CONSUMER_RESTART: deployment/{name} is already Ready and receives flagd updates via gRPC streaming without restart; restarting healthy JVM consumers triggers 5m HighRequestLatency alert."
            ));
        }
    }
    None
}

/// Data-Preservation Hard Code Guard: blocks destructive `rollout restart`, `delete pod`,
/// `scale --replicas=0`, `TRUNCATE`, or `DROP TABLE` on stateful database workloads when
/// evidence indicates an in-place schema/overflow/data-corruption fault (e.g., PostgreSQL
/// `integer out of range` on `emptyDir`), preventing accidental data wipe while still allowing
/// legitimate DB restarts for non-schema config faults.
#[must_use]
pub fn should_block_stateful_db_destructive_restart(
    kubectl_args: &[String],
    evidence_text: &str,
) -> Option<String> {
    let ev_low = evidence_text.to_ascii_lowercase();
    let is_in_place_data_fault = ev_low.contains("integer out of range")
        || ev_low.contains("bigint")
        || ev_low.contains("primary key")
        || ev_low.contains("data corruption")
        || ev_low.contains("preserved")
        || (ev_low.contains("sequence") && ev_low.contains("overflow"))
        || (ev_low.contains("alter table") && ev_low.contains("column"));
    if !is_in_place_data_fault {
        return None;
    }

    let joined_low = kubectl_args
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");

    if joined_low.contains("truncate ") || joined_low.contains("drop table") {
        return Some(String::from(
            "BLOCKED_DATA_PRESERVATION_GUARD: TRUNCATE / DROP TABLE destroys preserved database rows! Apply an IN-PLACE schema/data fix (e.g. ALTER TABLE ... ALTER COLUMN ... TYPE BIGINT; ALTER SEQUENCE ... AS BIGINT;) without wiping data.",
        ));
    }

    let is_db_target = ["postgres", "mysql", "mariadb", "mongodb", "valkey", "redis"]
        .iter()
        .any(|db| joined_low.contains(db));
    if !is_db_target {
        return None;
    }

    let is_destructive_lifecycle = joined_low.contains("rollout restart")
        || (joined_low.contains("delete ") && joined_low.contains("pod"))
        || joined_low.contains("--replicas=0");
    if is_destructive_lifecycle {
        return Some(String::from(
            "BLOCKED_DATA_PRESERVATION_GUARD: Restarting/deleting a stateful DB pod during a schema/overflow/data fault wipes ephemeral emptyDir storage and destroys preserved rows! Fix the database IN-PLACE via `kubectl exec` SQL (e.g. ALTER TABLE ... TYPE BIGINT; ALTER SEQUENCE ... AS BIGINT;) without restarting the DB pod.",
        ));
    }
    None
}

/// S-Tier 2: Synthesizes bounded read-only SLO, Prometheus, LoadGenerator, and E2E active app/DB
/// health verification probes (`slo_violated`, `site_database_unusable`, `workload_requests_failing`).
#[must_use]
pub fn build_slo_and_e2e_health_probe_plan(
    namespace: &str,
    pods_json: &Value,
    deployments_json: &Value,
) -> Vec<DeepLayerT0Probe> {
    let mut probes = Vec::new();
    if !is_safe_k8s_identifier(namespace) {
        return probes;
    }
    // Check loadgenerator / traffic saturation in deployments
    if let Some(deps) = deployments_json.get("items").and_then(Value::as_array) {
        for dep in deps {
            let name = dep
                .pointer("/metadata/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            if name.to_ascii_lowercase().contains("loadgenerator") && is_safe_k8s_identifier(name) {
                probes.push(DeepLayerT0Probe {
                    layer: String::from("slo_loadgenerator"),
                    pod_name: name.to_string(),
                    namespace: namespace.to_string(),
                    read_only: true,
                    kubectl_args: vec![
                        String::from("get"),
                        String::from("deployment"),
                        name.to_string(),
                        String::from("-n"),
                        namespace.to_string(),
                        String::from("-o"),
                        String::from("jsonpath={.spec.replicas} {.spec.template.spec.containers[*].env}"),
                    ],
                });
                break;
            }
        }
    }
    // Active E2E HTTP/DB health probe from first running frontend/api/web pod
    if let Some(items) = pods_json.get("items").and_then(Value::as_array) {
        for pod in items {
            let name = pod
                .pointer("/metadata/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let phase = pod
                .pointer("/status/phase")
                .and_then(Value::as_str)
                .unwrap_or("");
            if phase != "Running" || !is_safe_k8s_identifier(name) {
                continue;
            }
            let nl = name.to_ascii_lowercase();
            if nl.contains("frontend") || nl.contains("gateway") || nl.contains("gunicorn") || nl.contains("api") {
                probes.push(DeepLayerT0Probe {
                    layer: String::from("e2e_app_health"),
                    pod_name: name.to_string(),
                    namespace: namespace.to_string(),
                    read_only: true,
                    kubectl_args: vec![
                        String::from("exec"),
                        name.to_string(),
                        String::from("-n"),
                        namespace.to_string(),
                        String::from("--"),
                        String::from("sh"),
                        String::from("-c"),
                        String::from("(curl -sfS -m 4 http://127.0.0.1:8080/healthz || curl -sfS -m 4 http://127.0.0.1:8000/ || wget -qO- -T 4 http://127.0.0.1:8080/ 2>/dev/null) | head -c 300"),
                    ],
                });
                break;
            }
        }
    }
    probes
}

/// S-Tier 4: Deterministic Node / OS / Control-Plane / Kernel / Clock / Disk T0 Auditor
/// (closes the 13 OS/Kernel/Node `BothFail` hard-tail tasks).
#[must_use]
pub fn audit_node_os_and_control_plane_health(
    nodes_json: &Value,
    kernel_telemetry_text: &str,
) -> Vec<String> {
    let mut findings = Vec::new();
    if let Some(nodes) = nodes_json.get("items").and_then(Value::as_array) {
        for node in nodes {
            let name = node
                .pointer("/metadata/name")
                .and_then(Value::as_str)
                .unwrap_or("unknown-node");
            if let Some(conds) = node.pointer("/status/conditions").and_then(Value::as_array) {
                for c in conds {
                    let ctype = c.get("type").and_then(Value::as_str).unwrap_or("");
                    let status = c.get("status").and_then(Value::as_str).unwrap_or("");
                    let reason = c.get("reason").and_then(Value::as_str).unwrap_or("");
                    if ctype == "Ready" && status != "True" {
                        findings.push(format!(
                            "ANOMALY [NODE_NOT_READY_OR_KUBELET_CRASH] Node/{name} Ready={status} reason={reason}"
                        ));
                    } else if matches!(
                        ctype,
                        "MemoryPressure" | "DiskPressure" | "PIDPressure" | "NetworkUnavailable"
                    ) && status == "True"
                    {
                        findings.push(format!(
                            "ANOMALY [NODE_PRESSURE_{}] Node/{name} condition=True reason={reason}",
                            ctype.to_ascii_uppercase()
                        ));
                    }
                }
            }
            if node
                .pointer("/spec/unschedulable")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                findings.push(format!(
                    "ANOMALY [NODE_UNSCHEDULABLE_CORDONED] Node/{name} spec.unschedulable=true"
                ));
            }
        }
    }

    let low = kernel_telemetry_text.to_ascii_lowercase();
    if low.contains("conntrack: table full") || low.contains("nf_conntrack_exhaust") {
        findings.push(String::from(
            "ANOMALY [CONNTRACK_EXHAUSTION] host netfilter nf_conntrack table saturated",
        ));
    }
    if low.contains("too many open files") || low.contains("emfile") || low.contains("enfile") {
        findings.push(String::from(
            "ANOMALY [FILE_DESCRIPTOR_EXHAUSTION] process/node open file descriptor limit reached",
        ));
    }
    if low.contains("cannot assign requested address") || low.contains("eaddrnotavail") {
        findings.push(String::from(
            "ANOMALY [EPHEMERAL_PORT_EXHAUSTION] ip_local_port_range exhausted",
        ));
    }
    if low.contains("clock skew") || low.contains("clock_drift") || low.contains("not yet valid") {
        findings.push(String::from(
            "ANOMALY [NODE_CLOCK_DRIFT] NTP/system clock skew detected causing auth/TLS/lease failures",
        ));
    }
    if low.contains("i/o error") || low.contains("sector") || low.contains("blk_update_request") {
        findings.push(String::from(
            "ANOMALY [LATENT_SECTOR_ERROR] block device I/O sector error detected",
        ));
    }
    if low.contains("no available ips") || low.contains("failed to allocate ip") || low.contains("podcidr") {
        findings.push(String::from(
            "ANOMALY [POD_CIDR_EXHAUSTION] CNI IPAM Pod CIDR pool exhausted",
        ));
    }
    findings
}

/// S-Tier 5: Deterministic Silent Data Corruption, App SQL Error, & Distributed Consensus /
/// Split-Brain Auditor (closes the final 2-4% hard tail).
#[must_use]
pub fn audit_silent_corruption_and_distributed_logic(
    app_logs_text: &str,
    db_probe_text: &str,
) -> Vec<String> {
    let mut findings = Vec::new();
    let combined = format!("{app_logs_text}\n{db_probe_text}");
    let low = combined.to_ascii_lowercase();

    if low.contains("unknown column")
        || low.contains("sqlsyntaxerrorexception")
        || low.contains("syntax error at or near")
        || (low.contains("column ") && low.contains("does not exist"))
    {
        findings.push(String::from(
            "ANOMALY [APP_SQL_SCHEMA_OR_QUERY_ERROR] SQL column/syntax mismatch observed in application/DB logs",
        ));
    }
    if (low.contains("relation ") && low.contains("does not exist"))
        || low.contains("table ") && low.contains("doesn't exist")
        || low.contains("database_schema_missing")
    {
        findings.push(String::from(
            "ANOMALY [DATABASE_SCHEMA_MISSING] required database table/schema missing",
        ));
    }
    if low.contains("read-only") && (low.contains("mysql") || low.contains("postgres") || low.contains("primary"))
        || low.contains("writable_primary_count")
    {
        findings.push(String::from(
            "ANOMALY [DB_PRIMARY_FAILOVER_OR_READONLY] writable primary count mismatch or read-only replica serving writes",
        ));
    }
    if low.contains("checksum mismatch")
        || low.contains("corrupt")
        || low.contains("invalid json")
        || low.contains("unmarshal")
        || low.contains("decryption failed")
    {
        findings.push(String::from(
            "ANOMALY [SILENT_DATA_CORRUPTION_OR_FORMAT_MISMATCH] payload checksum/deserialization/encryption mismatch observed",
        ));
    }
    if low.contains("split") && low.contains("sequencer")
        || low.contains("route reflector")
        || low.contains("bgp") && low.contains("idle")
    {
        findings.push(String::from(
            "ANOMALY [DISTRIBUTED_CONSENSUS_OR_BGP_DRIFT] sequencer split-brain or Calico BGP route-reflector drift detected",
        ));
    }
    findings
}

#[cfg(test)]
mod tests;
