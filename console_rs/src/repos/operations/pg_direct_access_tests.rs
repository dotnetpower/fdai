// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::detect_pg_query_tool_name;

#[test]
fn detects_interactive_query_tools_without_matching_service_clients() {
    assert_eq!(detect_pg_query_tool_name("psql"), Some("psql"));
    assert_eq!(
        detect_pg_query_tool_name("DBeaver 24.2.0 - Main"),
        Some("DBeaver")
    );
    assert_eq!(
        detect_pg_query_tool_name("DataGrip 2026.1"),
        Some("DataGrip")
    );
    assert_eq!(detect_pg_query_tool_name("pgAdmin 4"), Some("pgAdmin"));
    assert_eq!(
        detect_pg_query_tool_name("Azure Data Studio"),
        Some("Azure Data Studio")
    );
    assert_eq!(detect_pg_query_tool_name("fdai-core-control-plane"), None);
    assert_eq!(detect_pg_query_tool_name("fdai-operator-service"), None);
    assert_eq!(detect_pg_query_tool_name(""), None);
}

#[test]
fn gpu_inventory_filters_synthetic_seed_and_maps_azure_gpu_skus() {
    use super::{infer_azure_gpu_model, is_synthetic_gpu_observation, is_vm_power_state_stopped};
    use serde_json::json;

    let synth = json!({
        "event_id": "gpu-live-1",
        "correlation_id": "gpu-live-observation",
        "detail": { "gpu_id": "gpu-h100-0", "source": "azure_monitor" }
    });
    assert!(is_synthetic_gpu_observation(
        "runtime:gpu-observation:gpu-h100-0:1",
        &synth,
        synth.get("detail").unwrap_or(&synth)
    ));

    let real_local = json!({
        "detail": { "gpu_id": "GPU-5bfc", "source": "nvidia_smi", "evidence_origin": "authenticated_live_observation" }
    });
    assert!(!is_synthetic_gpu_observation(
        "runtime:gpu-observation:nvidia-smi:abc",
        &real_local,
        real_local.get("detail").unwrap_or(&real_local)
    ));

    assert_eq!(
        infer_azure_gpu_model("Standard_NV6ads_A10_v5").as_deref(),
        Some("NVIDIA A10 (Standard_NV6ads_A10_v5)")
    );
    assert_eq!(
        infer_azure_gpu_model("Standard_NC24ads_A100_v4").as_deref(),
        Some("NVIDIA A100 (Standard_NC24ads_A100_v4)")
    );
    assert_eq!(infer_azure_gpu_model("Standard_D4ds_v4"), None);
    assert!(is_vm_power_state_stopped("PowerState/deallocated"));
    assert!(is_vm_power_state_stopped("VM stopped"));
    assert!(!is_vm_power_state_stopped("PowerState/running"));
}
