// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Precision-hardened CVE-to-ontology canonical resource inference and word-boundary matching.
//!
//! Eliminates false positives (substring collisions like `"aks"` in `"leaks"`, `"network"` in
//! third-party vendor names, `"kernel"` in Apple/Android mobile advisories, `"registry"` in
//! `"Windows Registry"`), over-detections, and false negatives (missing Azure PaaS services and
//! canonical ontology resource types).

use std::collections::HashSet;

/// Returns `true` when `token` occurs in lowercased `hay` bounded by start/end or non-ASCII-alphanumeric
/// characters on both sides. Prevents substring collisions such as `"aks"` matching `"leaks"` or
/// `"databricks"`, `"acr"` matching `"acrobat"` or `"macro"`, and `"pop"` matching `"popup"`.
#[must_use]
pub(super) fn contains_word_token(hay: &str, token: &str) -> bool {
    if token.is_empty() || hay.len() < token.len() {
        return false;
    }
    let bytes = hay.as_bytes();
    let tlen = token.len();
    let mut offset = 0usize;
    while let Some(rel) = hay[offset..].find(token) {
        let start = offset + rel;
        let end = start + tlen;
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        offset = start + 1;
        while offset < hay.len() && !hay.is_char_boundary(offset) {
            offset += 1;
        }
    }
    false
}

/// Returns `true` when an advisory clearly targets a non-Azure mobile/client OS or third-party
/// network/hardware appliance rather than an Azure IaaS/PaaS service.
/// Advisories explicitly mentioning `"azure"` are never excluded here.
#[must_use]
pub(super) fn is_non_azure_endpoint_or_appliance_advisory(hay_low: &str) -> bool {
    if contains_word_token(hay_low, "azure") {
        return false;
    }
    const NON_AZURE_TARGETS: &[&str] = &[
        "apple ios",
        "apple ipados",
        "apple macos",
        "apple watchos",
        "apple tvos",
        "apple visionos",
        "apple safari",
        "apple webkit",
        "macos",
        "ipados",
        "watchos",
        "tvos",
        "ios and ipados",
        "xnu kernel",
        "google android",
        "android kernel",
        "android os",
        "qualcomm",
        "arm mali",
        "mediatek",
        "samsung galaxy",
        "chromeos",
        "fortinet",
        "fortios",
        "fortigate",
        "fortimanager",
        "fortianalyzer",
        "fortiproxy",
        "palo alto",
        "pan-os",
        "globalprotect",
        "ivanti",
        "pulse connect",
        "barracuda",
        "sonicwall",
        "juniper",
        "junos",
        "cisco ios",
        "cisco asa",
        "cisco ftd",
        "cisco nx-os",
        "cisco ise",
        "cisco anyconnect",
        "citrix netscaler",
        "citrix adc",
        "f5 big-ip",
        "check point",
        "zyxel",
        "mikrotik",
        "ubiquiti",
        "tp-link",
        "d-link",
        "netgear",
        "qnap",
        "synology",
        "vmware esxi",
        "vmware vcenter",
        "sophos",
        "watchguard",
        "aruba",
        "adobe acrobat",
        "adobe reader",
    ];
    NON_AZURE_TARGETS
        .iter()
        .any(|pat| contains_word_token(hay_low, pat))
}

/// Deterministically infers canonical Azure cloud resource types for explicit Azure PaaS/IaaS
/// managed service names when upstream feeds omit `canonical_resource_types`.
/// Intentionally leaves generic guest-OS/runtime libraries (e.g. `.NET Framework`, `OpenSSL`,
/// `Windows Server`) unmapped here so callers apply OS/workload scoping or fail closed.
#[must_use]
pub(super) fn infer_canonical_azure_resource_types_expanded(
    primary_product: &str,
    affected_products: &[String],
) -> Vec<String> {
    let mut hay_parts = Vec::with_capacity(1 + affected_products.len());
    if !primary_product.trim().is_empty() {
        hay_parts.push(primary_product.trim().to_ascii_lowercase());
    }
    for p in affected_products {
        let low = p.trim().to_ascii_lowercase();
        if !low.is_empty() && !low.starts_with("msrc-prod-") {
            hay_parts.push(low);
        }
    }
    let hay = hay_parts.join(" ");
    if hay.is_empty() {
        return Vec::new();
    }

    let rules: &[(&[&str], &str)] = &[
        (&["azure api management", "apimanagement"], "api-gateway"),
        (&["azure kubernetes service"], "kubernetes-cluster"),
        (&["azure container apps"], "compute.container-app"),
        (&["azure container instances"], "compute.container-group"),
        (&["azure container registry"], "container-registry"),
        (&["azure app service", "azure spring apps", "azure static web apps"], "compute.web-app"),
        (&["azure functions"], "compute.function"),
        (&["azure key vault"], "secret-store"),
        (&["azure storage", "azure blob storage", "azure files", "azure data lake"], "object-storage"),
        (&["azure cache for redis", "azure managed redis"], "cache"),
        (&["azure sql managed instance"], "sql-managed-instance"),
        (&["azure arc-enabled sql", "azure arc sql"], "arc-sql-server"),
        (&["azure database for postgresql"], "postgresql-server"),
        (&["azure database for mysql"], "mysql-server"),
        (&["azure cosmos db"], "nosql-database"),
        (&["azure data explorer"], "data-explorer-cluster"),
        (&["azure data factory"], "data-factory"),
        (&["azure synapse"], "synapse-workspace"),
        (&["azure databricks"], "databricks-workspace"),
        (&["azure application gateway", "azure web application firewall"], "network.application-gateway"),
        (&["azure firewall"], "network.firewall"),
        (&["azure front door", "azure cdn"], "network.cdn-profile"),
        (&["azure load balancer"], "network.load-balancer"),
        (&["azure vpn gateway", "azure expressroute", "azure virtual wan"], "network.vpn-gateway"),
        (&["azure service bus"], "service-bus-namespace"),
        (&["azure event hubs"], "event-hub"),
        (&["azure event grid"], "event-grid-namespace"),
        (&["azure bastion"], "network.bastion-host"),
        (&["azure logic apps"], "workflow.logic-app"),
        (&["azure monitor", "azure log analytics"], "log-workspace"),
        (&["azure openai", "azure ai services", "cognitive services"], "llm-endpoint"),
        (&["azure machine learning"], "ml-workspace"),
        (&["azure iot hub"], "iot-hub"),
        (&["azure automation"], "automation-account"),
        (&["microsoft purview", "azure purview"], "data-governance-account"),
        (&["azure backup"], "backup-vault"),
        (&["azure virtual desktop"], "avd-hostpool"),
        (&["azure virtual machine scale set", "azure vmss"], "vm-scale-set"),
        (&["azure virtual machine", "azure linux"], "compute.vm"),
    ];

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (patterns, canonical) in rules {
        if patterns.iter().any(|pat| contains_word_token(&hay, pat)) && seen.insert(*canonical) {
            out.push((*canonical).to_string());
        }
    }

    // Only emit generic `sql-server` when `"azure sql"` is not solely `"azure sql managed instance"`
    // or `"azure arc-enabled sql"`, avoiding over-detection on regular SQL Database servers.
    let has_azure_sql = contains_word_token(&hay, "azure sql");
    let has_mi_only = contains_word_token(&hay, "azure sql managed instance")
        && !contains_word_token(&hay, "azure sql database")
        && !contains_word_token(&hay, "azure sql server");
    let has_arc_only = (contains_word_token(&hay, "azure arc-enabled sql")
        || contains_word_token(&hay, "azure arc sql"))
        && !contains_word_token(&hay, "azure sql database")
        && !contains_word_token(&hay, "azure sql server");
    if has_azure_sql && !has_mi_only && !has_arc_only && seen.insert("sql-server") {
        out.push("sql-server".to_string());
    }

    out
}

/// Precision-hardened canonical resource inference for live CVE feeds (MSRC SUG, CISA KEV, NVD).
/// Uses word-boundary checks and explicit non-Azure mobile/appliance exclusion so unrelated CVEs
/// never collide with Azure ontology resource types.
#[must_use]
pub(super) fn infer_live_cve_canonical_resource_types(
    product_name: &str,
    title: &str,
) -> Vec<String> {
    let low = format!("{product_name} {title}").to_ascii_lowercase();
    if low.trim().is_empty() {
        return Vec::new();
    }

    let mut out = infer_canonical_azure_resource_types_expanded(
        product_name,
        &[title.to_string()],
    );
    let mut push_unique = |rt: &str| {
        if !out.iter().any(|x| x == rt) {
            out.push(rt.to_string());
        }
    };

    if is_non_azure_endpoint_or_appliance_advisory(&low) {
        return out;
    }

    // Kubernetes / AKS cluster runtime components (word-bounded: never matches "leaks"/"breaks").
    if contains_word_token(&low, "kubernetes")
        || contains_word_token(&low, "aks")
        || contains_word_token(&low, "kubelet")
        || contains_word_token(&low, "kube-apiserver")
        || contains_word_token(&low, "ingress-nginx")
        || contains_word_token(&low, "containerd")
        || contains_word_token(&low, "runc")
    {
        push_unique("kubernetes-cluster");
    }

    // Compute VM guest OS, server workloads, and NVIDIA GPU Display Driver stack.
    let is_windows_vm_workload = contains_word_token(&low, "windows server")
        || contains_word_token(&low, "microsoft windows")
        || contains_word_token(&low, "windows 10")
        || contains_word_token(&low, "windows 11")
        || contains_word_token(&low, "windows kernel")
        || contains_word_token(&low, "win32k")
        || contains_word_token(&low, "exchange server")
        || contains_word_token(&low, "microsoft exchange")
        || contains_word_token(&low, "sharepoint")
        || contains_word_token(&low, "internet information services")
        || contains_word_token(&low, "microsoft iis")
        || low.contains("(iis)")
        || contains_word_token(&low, "sql server");
    let is_linux_vm_workload = contains_word_token(&low, "linux kernel")
        || contains_word_token(&low, "ubuntu")
        || contains_word_token(&low, "debian")
        || contains_word_token(&low, "red hat")
        || contains_word_token(&low, "rhel")
        || contains_word_token(&low, "suse")
        || contains_word_token(&low, "centos")
        || contains_word_token(&low, "rocky linux")
        || contains_word_token(&low, "almalinux")
        || contains_word_token(&low, "oracle linux")
        || contains_word_token(&low, "alpine linux")
        || contains_word_token(&low, "azure linux")
        || contains_word_token(&low, "cbl-mariner")
        || contains_word_token(&low, "openssh")
        || contains_word_token(&low, "systemd")
        || contains_word_token(&low, "glibc");
    let is_nvidia_gpu_workload = contains_word_token(&low, "nvidia")
        && (contains_word_token(&low, "gpu")
            || low.contains("display driver")
            || contains_word_token(&low, "vgpu")
            || contains_word_token(&low, "cuda")
            || contains_word_token(&low, "dcgm"));

    if is_windows_vm_workload || is_linux_vm_workload || is_nvidia_gpu_workload {
        push_unique("compute.vm");
    }

    // Azure Key Vault / Entra ID (canonical ontology names).
    if contains_word_token(&low, "key vault") {
        push_unique("secret-store");
    }
    if contains_word_token(&low, "microsoft entra")
        || contains_word_token(&low, "entra id")
        || contains_word_token(&low, "azure active directory")
        || contains_word_token(&low, "azure ad")
    {
        push_unique("managed-identity");
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_token_blocks_substring_collisions_while_matching_real_tokens() {
        assert!(!contains_word_token("memory leaks in parser", "aks"));
        assert!(!contains_word_token("databricks workspace", "aks"));
        assert!(!contains_word_token("adobe acrobat reader", "acr"));
        assert!(!contains_word_token("office macro vulnerability", "acr"));
        assert!(!contains_word_token("tls key exchange vulnerability", "exchange server"));
        assert!(contains_word_token("azure aks cluster", "aks"));
        assert!(contains_word_token("aks-01 nodepool", "aks"));
        assert!(contains_word_token("azure container registry (acr)", "acr"));
    }

    #[test]
    fn live_cve_inference_eliminates_false_positives_on_non_azure_and_ambiguous_titles() {
        // Substring "aks" inside "leaks" must NEVER map to kubernetes-cluster
        assert!(infer_live_cve_canonical_resource_types(
            "Generic Web App",
            "Memory leaks in HTTP header parser"
        )
        .is_empty());

        // "key exchange" must NEVER map to compute.vm
        assert!(infer_live_cve_canonical_resource_types(
            "OpenSSL-like Library",
            "TLS Diffie-Hellman key exchange downgrade"
        )
        .is_empty());

        // Third-party network/hardware appliances must NEVER map to Azure gateways or VMs
        assert!(infer_live_cve_canonical_resource_types(
            "Fortinet FortiOS",
            "FortiGate SSL-VPN firewall heap buffer overflow"
        )
        .is_empty());
        assert!(infer_live_cve_canonical_resource_types(
            "Barracuda Networks ESG",
            "Command injection in email security gateway"
        )
        .is_empty());
        assert!(infer_live_cve_canonical_resource_types(
            "QNAP QTS",
            "Network storage NAS authentication bypass"
        )
        .is_empty());

        // Mobile / Apple / Arm Mali kernels must NEVER map to Azure compute.vm
        assert!(infer_live_cve_canonical_resource_types(
            "Apple iOS and iPadOS",
            "XNU kernel memory corruption"
        )
        .is_empty());
        assert!(infer_live_cve_canonical_resource_types(
            "Arm Mali GPU Kernel Driver",
            "Use-after-free in Mali kernel driver"
        )
        .is_empty());
    }

    #[test]
    fn live_cve_inference_covers_real_azure_paas_and_server_workloads_without_fn() {
        assert_eq!(
            infer_live_cve_canonical_resource_types(
                "Azure Key Vault",
                "Privilege escalation in Azure Key Vault"
            ),
            vec!["secret-store".to_string()]
        );
        assert_eq!(
            infer_live_cve_canonical_resource_types(
                "Azure Firewall",
                "Denial of service in Azure Firewall"
            ),
            vec!["network.firewall".to_string()]
        );
        assert_eq!(
            infer_live_cve_canonical_resource_types(
                "Azure SQL Managed Instance",
                "Elevation of privilege in Azure SQL Managed Instance"
            ),
            vec!["sql-managed-instance".to_string()]
        );
        assert_eq!(
            infer_live_cve_canonical_resource_types(
                "NVIDIA GPU Display Driver",
                "NVIDIA GPU Display Driver for Linux privilege escalation"
            ),
            vec!["compute.vm".to_string()]
        );
        assert_eq!(
            infer_live_cve_canonical_resource_types(
                "Kubernetes",
                "kube-apiserver authorization bypass"
            ),
            vec!["kubernetes-cluster".to_string()]
        );
    }

    #[test]
    fn ontology_hint_buckets_block_ambiguous_fp_and_cover_all_azure_paas_types() {
        use super::super::catalog_documents::{
            compute_hint_canon_mask, compute_resource_canon_mask,
        };

        let acr_mask = compute_resource_canon_mask("microsoft.containerregistry/registries");
        let redis_mask = compute_resource_canon_mask("microsoft.cache/redis");
        let oracle_mask = compute_resource_canon_mask("oracle.database/cloudvmclusters");
        let app_mask = compute_resource_canon_mask("microsoft.web/sites");
        let kv_mask = compute_resource_canon_mask("microsoft.keyvault/vaults");
        let rsv_mask = compute_resource_canon_mask("microsoft.recoveryservices/vaults");
        let fw_mask = compute_resource_canon_mask("microsoft.network/azurefirewalls");
        let cosmos_mask = compute_resource_canon_mask("microsoft.documentdb/databaseaccounts");
        let ml_mask = compute_resource_canon_mask("microsoft.machinelearningservices/workspaces");

        // False-positive collisions eliminated:
        assert_eq!(compute_hint_canon_mask("windows registry") & acr_mask, 0);
        assert_eq!(compute_hint_canon_mask("adobe acrobat reader") & acr_mask, 0);
        assert_eq!(compute_hint_canon_mask("dns cache poisoning") & redis_mask, 0);
        assert_eq!(compute_hint_canon_mask("padding oracle attack") & oracle_mask, 0);
        assert_eq!(compute_hint_canon_mask("xml node parser") & app_mask, 0);
        assert_eq!(compute_hint_canon_mask("secret-store") & rsv_mask, 0);
        assert_ne!(compute_hint_canon_mask("secret-store") & kv_mask, 0);
        assert_ne!(compute_hint_canon_mask("backup-vault") & rsv_mask, 0);

        // Previously missing Azure PaaS canonical types (FN eliminated):
        assert_ne!(compute_hint_canon_mask("network.firewall") & fw_mask, 0);
        assert_ne!(compute_hint_canon_mask("nosql-database") & cosmos_mask, 0);
        assert_ne!(compute_hint_canon_mask("ml-workspace") & ml_mask, 0);
        // Exact canonical short rule resource types still work:
        assert_ne!(compute_hint_canon_mask("cache") & redis_mask, 0);

        // Plural Azure ARM resource type hints still match canonical resource buckets:
        let aks_pool_mask = compute_resource_canon_mask("kubernetes-node-pool");
        let storage_mask = compute_resource_canon_mask("object-storage");
        let vm_mask = compute_resource_canon_mask("compute.vm");
        let nsg_mask = compute_resource_canon_mask("network.nsg");
        assert_ne!(
            compute_hint_canon_mask("microsoft.containerservice/managedclusters") & aks_pool_mask,
            0
        );
        assert_ne!(
            compute_hint_canon_mask("microsoft.storage/storageaccounts") & storage_mask,
            0
        );
        assert_ne!(
            compute_hint_canon_mask("microsoft.compute/virtualmachines") & vm_mask,
            0
        );
        assert_ne!(
            compute_hint_canon_mask("microsoft.network/networksecuritygroups") & nsg_mask,
            0
        );
    }
}
