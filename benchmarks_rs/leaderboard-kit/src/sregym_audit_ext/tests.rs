// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use serde_json::json;

#[test]
fn extended_audit_catches_flagd_cpu_throttle_probe_ingress_hpa_priority_psa() {
    let core = vec![
        json!({
            "kind": "ConfigMap",
            "metadata": {"name": "flagd-config"},
            "data": {"demo.flagd.json": "{\"flags\":{\"adHighCpu\":{\"state\":\"ENABLED\",\"defaultVariant\":\"on\",\"variants\":{\"on\":true,\"off\":false}}}}"}
        }),
        json!({
            "kind": "Service",
            "metadata": {"name": "api"},
            "spec": {"ports": [{"port": 80, "targetPort": 9999}]}
        }),
        json!({
            "kind": "Pod",
            "metadata": {"name": "api-abc"},
            "spec": {"containers": [{"name": "api", "ports": [{"containerPort": 8080}]}]},
            "status": {"initContainerStatuses": [{"name": "wait-db", "ready": false, "state": {"running": {}}}]}
        }),
    ];
    let workloads = vec![json!({
        "kind": "Deployment",
        "metadata": {"name": "geo"},
        "spec": {
            "replicas": 1,
            "template": {
                "spec": {
                    "volumes": [{"name": "cfg", "configMap": {"name": "missing-cm"}}],
                    "containers": [{
                        "name": "geo",
                        "resources": {"limits": {"cpu": "40m"}},
                        "livenessProbe": {"periodSeconds": 1, "failureThreshold": 1, "timeoutSeconds": 1}
                    }]
                }
            }
        }
    })];
    let ings = vec![json!({
        "kind": "Ingress",
        "metadata": {"name": "web"},
        "spec": {"rules": [{"http": {"paths": [{"path": "/api", "backend": {"service": {"name": "ghost-svc", "port": {"number": 80}}}}]}}]}
    })];
    let hpas = vec![json!({
        "kind": "HorizontalPodAutoscaler",
        "metadata": {"name": "app-hpa"},
        "spec": {"scaleTargetRef": {"name": "api"}},
        "status": {"conditions": [{"type": "ScalingActive", "status": "False", "reason": "FailedGetResourceMetric", "message": "missing request for cpu"}]}
    })];
    let pcs = vec![json!({
        "kind": "PriorityClass",
        "metadata": {"name": "platform-medium"},
        "value": 1000,
        "globalDefault": true
    })];
    let ns_obj = json!({
        "kind": "Namespace",
        "metadata": {"name": "demo", "labels": {"pod-security.kubernetes.io/enforce": "restricted"}}
    });

    let mut all = audit_feature_flag_configmaps(&core, &workloads);
    all.extend(audit_workloads_and_wiring_extended(
        "demo",
        &core,
        &workloads,
        &ings,
        &hpas,
        &pcs,
        Some(&ns_obj),
    ));
    let joined = all.join("\n");
    assert!(joined.contains("ACTIVE_FEATURE_FLAG"), "{joined}");
    assert!(joined.contains("TINY_CPU_LIMIT_THROTTLING"), "{joined}");
    assert!(joined.contains("AGGRESSIVE_PROBE"), "{joined}");
    assert!(joined.contains("MISSING_CONFIGMAP"), "{joined}");
    assert!(joined.contains("INIT_CONTAINER_STUCK"), "{joined}");
    assert!(joined.contains("SERVICE_TARGET_PORT_MISMATCH"), "{joined}");
    assert!(joined.contains("INGRESS_MISROUTE"), "{joined}");
    assert!(joined.contains("HPA_UNHEALTHY"), "{joined}");
    assert!(joined.contains("PRIORITY_CLASS_GLOBAL_DEFAULT"), "{joined}");
    assert!(joined.contains("PSA_RESTRICTED_ENFORCED"), "{joined}");
}

#[test]
fn zero_false_positives_on_healthy_100m_cpu_and_dual_port_baselines() {
    let core = vec![
        json!({
            "kind": "Service",
            "metadata": {"name": "media-frontend"},
            "spec": {"ports": [{"port": 8081, "targetPort": 8080}]}
        }),
        json!({
            "kind": "Pod",
            "metadata": {"name": "media-frontend-abc"},
            "spec": {"containers": [{"name": "media-frontend", "ports": [{"containerPort": 8081}]}]},
            "status": {"phase": "Running", "containerStatuses": [{"name": "media-frontend", "ready": true}]}
        }),
    ];
    let workloads = vec![json!({
        "kind": "Deployment",
        "metadata": {"name": "cdn-static"},
        "spec": {
            "replicas": 1,
            "template": {
                "spec": {
                    "containers": [{
                        "name": "cdn-static",
                        "resources": {"limits": {"cpu": "100m", "memory": "64Mi"}}
                    }]
                }
            }
        }
    })];
    let res = audit_workloads_and_wiring_extended(
        "social-network",
        &core,
        &workloads,
        &[],
        &[],
        &[],
        None,
    );
    assert!(res.is_empty(), "expected zero baseline false positives, got: {res:?}");
}

#[test]
fn env_service_port_mismatch_and_cronjob_cpu_exclusion_work_accurately() {
    let core = vec![json!({
        "kind": "Service",
        "metadata": {"name": "erp-gunicorn"},
        "spec": {"ports": [{"port": 8000, "targetPort": 8000}]}
    })];
    let workloads = vec![
        json!({
            "kind": "Deployment",
            "metadata": {"name": "erp-frontend"},
            "spec": {
                "replicas": 1,
                "template": {
                    "spec": {
                        "containers": [{
                            "name": "nginx",
                            "env": [
                                {"name": "BACKEND", "value": "erp-gunicorn:8001"},
                                {"name": "HEALTHY_URL", "value": "http://erp-gunicorn:8000/api"}
                            ]
                        }]
                    }
                }
            }
        }),
        json!({
            "kind": "CronJob",
            "metadata": {"name": "audit-log-archiver"},
            "spec": {
                "jobTemplate": {
                    "spec": {
                        "template": {
                            "spec": {
                                "containers": [{
                                    "name": "archiver",
                                    "resources": {"limits": {"cpu": "50m"}}
                                }]
                            }
                        }
                    }
                }
            }
        }),
    ];
    let res = audit_workloads_and_wiring_extended(
        "frappe",
        &core,
        &workloads,
        &[],
        &[],
        &[],
        None,
    );
    let joined = res.join("\n");
    assert!(joined.contains("ENV_SERVICE_PORT_MISMATCH"), "{joined}");
    assert!(joined.contains("erp-gunicorn:8001"), "{joined}");
    assert!(!joined.contains("HEALTHY_URL"), "{joined}");
    assert!(!joined.contains("TINY_CPU_LIMIT_THROTTLING"), "{joined}");
}

#[test]
fn v17_audits_scaled_to_zero_wrong_dns_policy_and_webhook_timeout_cascade() {
    let core = vec![json!({
        "kind": "Service",
        "metadata": {"name": "user"},
        "spec": {"ports": [{"port": 8080, "targetPort": 8080}]}
    })];
    let workloads = vec![
        json!({
            "kind": "Deployment",
            "metadata": {"name": "user", "generation": 2},
            "spec": {"replicas": 0, "template": {"spec": {"containers": [{"name": "user"}]}}},
            "status": {"observedGeneration": 2, "readyReplicas": 0}
        }),
        json!({
            "kind": "Deployment",
            "metadata": {"name": "frontend"},
            "spec": {
                "replicas": 1,
                "template": {
                    "spec": {
                        "dnsPolicy": "Default",
                        "containers": [{"name": "frontend"}]
                    }
                }
            },
            "status": {"readyReplicas": 1}
        }),
    ];
    let res = audit_workloads_and_wiring_extended(
        "hotel-reservation",
        &core,
        &workloads,
        &[],
        &[],
        &[],
        None,
    )
    .join("\n");
    assert!(res.contains("DEPLOYMENT_SCALED_TO_ZERO"), "{res}");
    assert!(res.contains("WRONG_DNS_POLICY"), "{res}");

    let webhooks = vec![
        json!({
            "kind": "ValidatingWebhookConfiguration",
            "metadata": {"name": "compliance-a"},
            "webhooks": [{"name": "a.io", "failurePolicy": "Fail", "timeoutSeconds": 10, "clientConfig": {"service": {"namespace": "ops", "name": "hook-a"}}}]
        }),
        json!({
            "kind": "ValidatingWebhookConfiguration",
            "metadata": {"name": "compliance-b"},
            "webhooks": [{"name": "b.io", "failurePolicy": "Fail", "timeoutSeconds": 10, "clientConfig": {"service": {"namespace": "ops", "name": "hook-b"}}}]
        }),
    ];
    let eps = vec![json!({
        "kind": "Endpoints",
        "metadata": {"namespace": "ops", "name": "hook-a"},
        "subsets": [{"addresses": [{"ip": "10.0.0.1"}]}]
    })];
    let wh_res = audit_webhook_misconfig_and_timeouts(&webhooks, &eps).join("\n");
    assert!(wh_res.contains("WEBHOOK_MISCONFIG_OR_TIMEOUT"), "{wh_res}");
    assert!(wh_res.contains("0 ready endpoints"), "{wh_res}");
    assert!(wh_res.contains("cumulative_custom_webhook_timeout=20s"), "{wh_res}");
}

#[test]
fn v20_replicaset_revision_drift_recovers_exact_prior_image_and_removed_env() {
    let rs_items = vec![
        json!({
            "metadata": {
                "name": "product-catalog-aaa",
                "ownerReferences": [{"kind": "Deployment", "name": "product-catalog"}],
                "annotations": {"deployment.kubernetes.io/revision": "1"}
            },
            "spec": {
                "replicas": 0,
                "template": {"spec": {"containers": [{
                    "name": "product-catalog",
                    "image": "ghcr.io/open-telemetry/demo:1.12.0-product-catalog",
                    "env": [{"name": "CATALOG_PORT", "value": "3550"}]
                }]}}
            },
            "status": {"readyReplicas": 0}
        }),
        json!({
            "metadata": {
                "name": "product-catalog-bbb",
                "ownerReferences": [{"kind": "Deployment", "name": "product-catalog"}],
                "annotations": {"deployment.kubernetes.io/revision": "2"}
            },
            "spec": {
                "replicas": 1,
                "template": {"spec": {"containers": [{
                    "name": "product-catalog",
                    "image": "app-image:latest",
                    "env": []
                }]}}
            },
            "status": {"readyReplicas": 0}
        }),
    ];
    let hits = audit_replicaset_revision_drift("astronomy-shop", &rs_items);
    assert!(hits.iter().any(|h| h.contains("REPLICA_SET_REVISION_DRIFT")
        && h.contains("ghcr.io/open-telemetry/demo:1.12.0-product-catalog")
        && h.contains("env 'CATALOG_PORT' REMOVED")
        && h.contains("rollout undo deployment/product-catalog")));

    // v38: injected CPU limit throttle on a Ready 1/1 deployment is also caught via ReplicaSet resources diff
    let cpu_drift = vec![
        json!({
            "metadata": {
                "name": "ad-rev1",
                "ownerReferences": [{"kind": "Deployment", "name": "ad"}],
                "annotations": {"deployment.kubernetes.io/revision": "1"}
            },
            "spec": {
                "replicas": 0,
                "template": {"spec": {"containers": [{
                    "name": "ad",
                    "image": "ghcr.io/open-telemetry/demo:1.12.0-ad",
                    "resources": {"limits": {"memory": "300Mi"}}
                }]}}
            },
            "status": {"readyReplicas": 0}
        }),
        json!({
            "metadata": {
                "name": "ad-rev2",
                "ownerReferences": [{"kind": "Deployment", "name": "ad"}],
                "annotations": {"deployment.kubernetes.io/revision": "2"}
            },
            "spec": {
                "replicas": 1,
                "template": {"spec": {"containers": [{
                    "name": "ad",
                    "image": "ghcr.io/open-telemetry/demo:1.12.0-ad",
                    "resources": {"limits": {"cpu": "100m", "memory": "300Mi"}}
                }]}}
            },
            "status": {"readyReplicas": 1}
        }),
    ];
    let cpu_hits = audit_replicaset_revision_drift("astronomy-shop", &cpu_drift);
    assert!(cpu_hits.iter().any(|h| h.contains("REPLICA_SET_REVISION_DRIFT")
        && h.contains("Deployment/astronomy-shop/ad")
        && h.contains("resources:")
        && h.contains("100m")));
}

#[test]
fn v22_topology_rca_payload_extracts_service_edges_and_flagd_upstream() {
    let workloads = vec![
        json!({
            "kind": "Deployment",
            "metadata": {"name": "frontend", "annotations": {"deployment.kubernetes.io/revision": "1"}},
            "spec": {
                "replicas": 1,
                "template": {"spec": {"containers": [{"name": "fe", "env": [{"name": "PAYMENT_ADDR", "value": "payment:50051"}]}]}}
            },
            "status": {"readyReplicas": 1}
        }),
        json!({
            "kind": "Deployment",
            "metadata": {"name": "payment", "annotations": {"deployment.kubernetes.io/revision": "2"}},
            "spec": {"replicas": 1, "template": {"spec": {"containers": [{"name": "pay", "env": []}]}}},
            "status": {"readyReplicas": 0}
        }),
    ];
    let svcs = vec![json!({"kind": "Service", "metadata": {"name": "payment"}})];
    let audit = "ANOMALY [ACTIVE_FEATURE_FLAG] ConfigMap/flagd-config flag=paymentFailure target_workload=Deployment/payment";
    let payload = build_k8s_topology_rca_payload("astronomy-shop", &workloads, &svcs, audit);
    let nodes = payload["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let edges = payload["edges"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    assert!(nodes.iter().any(|n| n["node_id"] == "ConfigMap/flagd-config"));
    assert!(edges.iter().any(|e| e["src"] == "Deployment/payment" && e["dst"] == "Deployment/frontend"));
    assert!(edges.iter().any(|e| e["src"] == "ConfigMap/flagd-config" && e["dst"] == "Deployment/payment"));
}

#[test]
fn v25_detects_missing_service_sidecar_port_conflict_and_node_eviction() {
    let core = vec![
        json!({"kind": "Service", "metadata": {"name": "frontend"}, "spec": {"ports": [{"port": 5000}]}}),
        json!({
            "kind": "Pod",
            "metadata": {"name": "search-abc"},
            "spec": {"nodeName": "kind-worker2"},
            "status": {"phase": "Failed", "reason": "Evicted", "message": "The node had condition: [DiskPressure]."}
        }),
    ];
    let workloads = vec![
        json!({
            "kind": "Deployment",
            "metadata": {"name": "frontend"},
            "spec": {
                "replicas": 1,
                "template": {"spec": {"containers": [
                    {"name": "frontend", "ports": [{"containerPort": 5000}], "env": [{"name": "GEO_ADDR", "value": "geo:8083"}]},
                    {"name": "metrics-sidecar", "ports": [{"containerPort": 5000}]}
                ]}}
            }
        }),
        json!({
            "kind": "Deployment",
            "metadata": {"name": "geo"},
            "spec": {"replicas": 1, "template": {"spec": {"containers": [{"name": "geo", "ports": [{"containerPort": 8083}]}]}}}
        }),
    ];
    let out = audit_workloads_and_wiring_extended("hotel-reservation", &core, &workloads, &[], &[], &[], None).join("\n");
    assert!(out.contains("MISSING_SERVICE") && out.contains("Service/geo"), "{out}");
    assert!(out.contains("SIDECAR_PORT_CONFLICT") && out.contains("containerPort 5000"), "{out}");
    assert!(out.contains("NODE_EVICTION_PRESSURE") && out.contains("Node/kind-worker2"), "{out}");
}

#[test]
fn flagd_audit_matches_consumer_deployment_from_description_when_flag_name_omits_service() {
    let core = vec![json!({
        "kind": "ConfigMap",
        "metadata": {"name": "flagd-config"},
        "data": {
            "demo.flagd.json": r#"{"flags":{
                "failedReadinessProbe":{"state":"ENABLED","defaultVariant":"on","variants":{"on":true,"off":false},"description":"Fail cart service readiness probe"},
                "imageSlowLoad":{"state":"ENABLED","defaultVariant":"5sec","variants":{"5sec":5000,"off":0},"description":"Slow loading images in the frontend"}
            }}"#
        }
    })];
    let workloads = vec![
        json!({"kind": "Deployment", "metadata": {"name": "cart"}}),
        json!({"kind": "Deployment", "metadata": {"name": "frontend"}}),
        json!({"kind": "Deployment", "metadata": {"name": "flagd"}}),
    ];
    let res = audit_feature_flag_configmaps(&core, &workloads).join("\n");
    assert!(
        res.contains("failedReadinessProbe") && res.contains("target_workload=Deployment/cart"),
        "{res}"
    );
    assert!(
        res.contains("imageSlowLoad") && res.contains("target_workload=Deployment/frontend"),
        "{res}"
    );
}

#[test]
fn v26_detects_stale_host_aliases_dns_poisoning() {
    let workloads = vec![json!({
        "kind": "Deployment",
        "metadata": {"name": "checkout"},
        "spec": {
            "replicas": 1,
            "template": {"spec": {
                "hostAliases": [{"ip": "10.255.255.1", "hostnames": ["payment", "cart"]}],
                "containers": [{"name": "checkout", "ports": [{"containerPort": 5050}]}]
            }}
        }
    })];
    let out = audit_workloads_and_wiring_extended("astronomy-shop", &[], &workloads, &[], &[], &[], None).join("\n");
    assert!(out.contains("STALE_HOST_ALIASES") && out.contains("10.255.255.1"), "{out}");
}

#[test]
fn v29_detects_cronjob_init_sidecar_missing_restart_always() {
    let workloads = vec![json!({
        "kind": "CronJob",
        "metadata": {"name": "audit-log-archiver"},
        "spec": {
            "jobTemplate": {"spec": {"template": {"spec": {
                "initContainers": [{"name": "fluent-bit-sidecar", "command": ["sh", "-c", "sleep infinity"]}],
                "containers": [{"name": "archiver", "command": ["echo", "done"]}]
            }}}}
        }
    })];
    let out = audit_workloads_and_wiring_extended("hotel-reservation", &[], &workloads, &[], &[], &[], None).join("\n");
    assert!(out.contains("CRONJOB_INIT_SIDECAR_MISSING_RESTART_ALWAYS") && out.contains("initContainers/0/restartPolicy"), "{out}");
}
