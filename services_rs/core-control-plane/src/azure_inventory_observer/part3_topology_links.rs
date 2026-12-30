// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_topology_links` — distills Azure ARM resource properties and identities
//! into canonical CSP-neutral operational topology links (`attached_to`, `depends_on`), and hosts
//! paginated subscription discovery and 1,000-subscription chunked ARG querying.

#[allow(unused_imports)]
use super::*;
use super::outcome::{
    push_unique, FailureKind, FailureSource, ObserverFailure, RESOURCE_GRAPH_ERROR_PREFIX,
};

fn is_valid_arm_resource_ref(raw: &str) -> bool {
    let t = raw.trim();
    t.len() >= 20 && t.to_ascii_lowercase().starts_with("/subscriptions/")
}

fn push_unique_link(
    out: &mut Vec<ProjectedLink>,
    seen: &mut BTreeSet<(String, String, String)>,
    from_id: &str,
    from_type: &str,
    link_type: &str,
    target_arm_id: &str,
    to_type: &str,
) {
    if !is_valid_arm_resource_ref(target_arm_id) {
        return;
    }
    let to_id = to_neutral_id(target_arm_id);
    if to_id.is_empty() || to_id == from_id {
        return;
    }
    let key = (
        from_id.to_string(),
        link_type.to_string(),
        to_id.clone(),
    );
    if seen.insert(key) {
        out.push(ProjectedLink {
            from_id: from_id.to_string(),
            from_type: from_type.to_string(),
            link_type: link_type.to_string(),
            to_id,
            to_type: to_type.to_string(),
        });
    }
}

/// The network interfaces and scale sets to which a load balancer or application gateway sends
/// inbound traffic. Azure names their IP configurations, which are no resources of their own. A
/// load balancer pool without an inbound rule only serves outbound connections.
fn backends_with_inbound_traffic(raw_props: &Value, from_type: &str) -> BTreeSet<String> {
    let listed = |node: &Value, key: &str| node[key].as_array().cloned().unwrap_or_default();
    let mut ip_configs: Vec<Value> = Vec::new();
    for pool in listed(raw_props, "backendAddressPools") {
        let pool = &pool["properties"];
        let inbound = ["loadBalancingRules", "inboundNatRules"]
            .iter()
            .any(|rules| !listed(pool, rules).is_empty());
        if inbound || from_type == "network.application-gateway" {
            ip_configs.extend(listed(pool, "backendIPConfigurations"));
        }
    }
    for rule in listed(raw_props, "inboundNatRules") {
        ip_configs.push(rule["properties"]["backendIPConfiguration"].clone());
    }
    ip_configs
        .iter()
        .filter_map(|config| {
            let id = config["id"].as_str()?;
            let low = id.to_ascii_lowercase();
            // An instance of a scale set has interfaces that the inventory does not list.
            let name_at = ["/virtualmachinescalesets/", "/networkinterfaces/"]
                .iter()
                .find_map(|marker| Some(low.find(marker)? + marker.len()))?;
            let end = low[name_at..].find('/').map_or(low.len(), |at| name_at + at);
            id.get(..end).map(String::from)
        })
        .collect()
}

/// Extract operational topology links (`attached_to`, `depends_on`) from an Azure resource row
/// (including VNet peerings, NIC/VM/AKS/AppService/PrivateEndpoint/RBAC/ManagedIdentity edges).
pub(super) fn extract_resource_topology_links(
    row: &Value,
    raw_props: &Value,
    from_id: &str,
    from_type: &str,
) -> Vec<ProjectedLink> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();

    if let Some(peerings) = raw_props
        .get("virtualNetworkPeerings")
        .and_then(Value::as_array)
    {
        // A peering carries traffic only while both sides have it. When the other network goes, Azure
        // keeps this side and reports it as disconnected.
        let connected = |peering: &&Value| {
            peering
                .pointer("/properties/peeringState")
                .and_then(Value::as_str)
                .is_none_or(|state| state.trim().eq_ignore_ascii_case("connected"))
        };
        for p in peerings.iter().filter(connected).take(64) {
            if let Some(remote_id) = p
                .pointer("/properties/remoteVirtualNetwork/id")
                .or_else(|| p.pointer("/remoteVirtualNetwork/id"))
                .and_then(Value::as_str)
            {
                push_unique_link(
                    &mut out,
                    &mut seen,
                    from_id,
                    from_type,
                    "peered_with",
                    remote_id,
                    "network.vnet",
                );
            }
        }
    }

    if let Some(nsg_id) = raw_props
        .pointer("/networkSecurityGroup/id")
        .and_then(Value::as_str)
    {
        push_unique_link(
            &mut out,
            &mut seen,
            from_id,
            from_type,
            "attached_to",
            nsg_id,
            "network.nsg",
        );
    }
    if let Some(rt_id) = raw_props
        .pointer("/routeTable/id")
        .and_then(Value::as_str)
    {
        push_unique_link(
            &mut out,
            &mut seen,
            from_id,
            from_type,
            "routes_to",
            rt_id,
            "network.route-table",
        );
    }
    for ptr in [
        "/subnet/id",
        "/virtualNetworkSubnetId",
        "/vnetConfiguration/infrastructureSubnetId",
        "/network/delegatedSubnetResourceId",
        "/vnetSubnetID",
    ] {
        if let Some(s_id) = raw_props.pointer(ptr).and_then(Value::as_str) {
            let ltype = if matches!(from_type, "network.private-endpoint" | "kubernetes-node-pool") {
                "attached_to"
            } else {
                "depends_on"
            };
            push_unique_link(
                &mut out,
                &mut seen,
                from_id,
                from_type,
                ltype,
                s_id,
                "network.subnet",
            );
        }
    }

    if let Some(ip_cfgs) = raw_props.get("ipConfigurations").and_then(Value::as_array) {
        for cfg in ip_cfgs.iter().take(32) {
            if let Some(s_id) = cfg
                .pointer("/properties/subnet/id")
                .or_else(|| cfg.pointer("/subnet/id"))
                .and_then(Value::as_str)
            {
                push_unique_link(
                    &mut out,
                    &mut seen,
                    from_id,
                    from_type,
                    "attached_to",
                    s_id,
                    "network.subnet",
                );
            }
            if let Some(pip_id) = cfg
                .pointer("/properties/publicIPAddress/id")
                .or_else(|| cfg.pointer("/publicIPAddress/id"))
                .and_then(Value::as_str)
            {
                push_unique_link(
                    &mut out,
                    &mut seen,
                    from_id,
                    from_type,
                    "attached_to",
                    pip_id,
                    "network.public-ip",
                );
            }
        }
    }
    if let Some(vm_id) = raw_props
        .pointer("/virtualMachine/id")
        .and_then(Value::as_str)
    {
        push_unique_link(
            &mut out,
            &mut seen,
            from_id,
            from_type,
            "attached_to",
            vm_id,
            "compute.vm",
        );
    }

    if let Some(nics) = raw_props
        .pointer("/networkProfile/networkInterfaces")
        .and_then(Value::as_array)
    {
        for nic in nics.iter().take(16) {
            if let Some(nic_id) = nic.get("id").and_then(Value::as_str) {
                push_unique_link(
                    &mut out,
                    &mut seen,
                    from_id,
                    from_type,
                    "attached_to",
                    nic_id,
                    "network.nic",
                );
            }
        }
    }
    if let Some(os_disk_id) = raw_props
        .pointer("/storageProfile/osDisk/managedDisk/id")
        .and_then(Value::as_str)
    {
        push_unique_link(
            &mut out,
            &mut seen,
            from_id,
            from_type,
            "attached_to",
            os_disk_id,
            "storage.disk",
        );
    }
    if let Some(data_disks) = raw_props
        .pointer("/storageProfile/dataDisks")
        .and_then(Value::as_array)
    {
        for disk in data_disks.iter().take(32) {
            if let Some(did) = disk.pointer("/managedDisk/id").and_then(Value::as_str) {
                push_unique_link(
                    &mut out,
                    &mut seen,
                    from_id,
                    from_type,
                    "attached_to",
                    did,
                    "storage.disk",
                );
            }
        }
    }

    for conn_key in [
        "privateLinkServiceConnections",
        "manualPrivateLinkServiceConnections",
    ] {
        if let Some(conns) = raw_props.get(conn_key).and_then(Value::as_array) {
            for c in conns.iter().take(16) {
                if let Some(target_id) = c
                    .pointer("/properties/privateLinkServiceId")
                    .or_else(|| c.get("privateLinkServiceId"))
                    .and_then(Value::as_str)
                {
                    push_unique_link(
                        &mut out,
                        &mut seen,
                        from_id,
                        from_type,
                        "attached_to",
                        target_id,
                        "resource",
                    );
                }
            }
        }
    }

    if let Some(pools) = raw_props.get("agentPoolProfiles").and_then(Value::as_array) {
        for pool in pools.iter().take(32) {
            if let Some(s_id) = pool.get("vnetSubnetID").and_then(Value::as_str) {
                push_unique_link(
                    &mut out,
                    &mut seen,
                    from_id,
                    from_type,
                    "depends_on",
                    s_id,
                    "network.subnet",
                );
            }
        }
    }

    for (ptr, target_ty) in [
        ("/serverFarmId", "app-service-plan"),
        ("/managedEnvironmentId", "compute.container-app-environment"),
        ("/environmentId", "compute.container-app-environment"),
    ] {
        if let Some(tid) = raw_props.pointer(ptr).and_then(Value::as_str) {
            push_unique_link(
                &mut out,
                &mut seen,
                from_id,
                from_type,
                "depends_on",
                tid,
                target_ty,
            );
        }
    }

    if from_type == "authorization.role-assignment" {
        // An assignment on a management group or the tenant covers the whole subscription.
        let subscription = super::inherited_roles::scope_of_inherited(from_id)
            .and(row.get("subscriptionId").and_then(Value::as_str))
            .map(|id| format!("/subscriptions/{id}"));
        let scope_id = subscription
            .as_deref()
            .or_else(|| raw_props.get("scope").and_then(Value::as_str));
        if let Some(scope_id) = scope_id {
            push_unique_link(
                &mut out,
                &mut seen,
                from_id,
                from_type,
                "authorization_targets",
                scope_id,
                "resource",
            );
        }
    }

    if let Some(uamis) = row
        .pointer("/identity/userAssignedIdentities")
        .and_then(Value::as_object)
    {
        for uami_arm_id in uamis.keys().take(16) {
            push_unique_link(
                &mut out,
                &mut seen,
                from_id,
                from_type,
                "depends_on",
                uami_arm_id,
                "managed-identity",
            );
        }
    }

    // 10. PaaS VNet Service Endpoints / Network ACLs (Storage, Key Vault, Cosmos, Cognitive/OpenAI, Event Hubs)
    for vnet_rules_ptr in [
        "/networkAcls/virtualNetworkRules",
        "/networkRuleSet/virtualNetworkRules",
    ] {
        if let Some(rules) = raw_props.pointer(vnet_rules_ptr).and_then(Value::as_array) {
            for rule in rules.iter().take(64) {
                if let Some(s_id) = rule.get("id").and_then(Value::as_str) {
                    push_unique_link(
                        &mut out,
                        &mut seen,
                        from_id,
                        from_type,
                        "depends_on",
                        s_id,
                        "network.subnet",
                    );
                }
            }
        }
    }

    // 11. Load Balancer / Application Gateway / Azure Firewall / NAT Gateway / Bastion / VPN Gateway
    for arr_ptr in ["frontendIPConfigurations", "gatewayIPConfigurations"] {
        if let Some(cfgs) = raw_props.get(arr_ptr).and_then(Value::as_array) {
            for cfg in cfgs.iter().take(32) {
                if let Some(s_id) = cfg
                    .pointer("/properties/subnet/id")
                    .or_else(|| cfg.pointer("/subnet/id"))
                    .and_then(Value::as_str)
                {
                    push_unique_link(
                        &mut out,
                        &mut seen,
                        from_id,
                        from_type,
                        "attached_to",
                        s_id,
                        "network.subnet",
                    );
                }
                if let Some(pip_id) = cfg
                    .pointer("/properties/publicIPAddress/id")
                    .or_else(|| cfg.pointer("/publicIPAddress/id"))
                    .and_then(Value::as_str)
                {
                    push_unique_link(
                        &mut out,
                        &mut seen,
                        from_id,
                        from_type,
                        "attached_to",
                        pip_id,
                        "network.public-ip",
                    );
                }
            }
        }
    }
    for backend_id in backends_with_inbound_traffic(raw_props, from_type) {
        push_unique_link(
            &mut out,
            &mut seen,
            from_id,
            from_type,
            "routes_to",
            &backend_id,
            "resource",
        );
    }
    if let Some(fw_pol_id) = raw_props.pointer("/firewallPolicy/id").and_then(Value::as_str) {
        push_unique_link(
            &mut out,
            &mut seen,
            from_id,
            from_type,
            "depends_on",
            fw_pol_id,
            "network.firewall-policy",
        );
    }
    if let Some(pips) = raw_props.get("publicIpAddresses").and_then(Value::as_array) {
        for pip in pips.iter().take(16) {
            if let Some(pip_id) = pip.get("id").and_then(Value::as_str) {
                push_unique_link(
                    &mut out,
                    &mut seen,
                    from_id,
                    from_type,
                    "attached_to",
                    pip_id,
                    "network.public-ip",
                );
            }
        }
    }

    // 12. Log Analytics Workspace & Observability dependencies (App Insights, AKS omsagent, ACA)
    for ws_ptr in [
        "/WorkspaceResourceId",
        "/workspaceResourceId",
        "/workspaceId",
        "/addonProfiles/omsagent/config/logAnalyticsWorkspaceResourceID",
    ] {
        if let Some(ws_id) = raw_props.pointer(ws_ptr).and_then(Value::as_str) {
            push_unique_link(
                &mut out,
                &mut seen,
                from_id,
                from_type,
                "emits_to",
                ws_id,
                "monitoring.log-analytics",
            );
        }
    }

    // 13. Private DNS Zone Virtual Network Links & Disk Encryption Set
    if let Some(vnet_id) = raw_props.pointer("/virtualNetwork/id").and_then(Value::as_str) {
        push_unique_link(
            &mut out,
            &mut seen,
            from_id,
            from_type,
            "depends_on",
            vnet_id,
            "network.vnet",
        );
    }
    if let Some(des_id) = raw_props
        .pointer("/encryption/diskEncryptionSetId")
        .and_then(Value::as_str)
    {
        push_unique_link(
            &mut out,
            &mut seen,
            from_id,
            from_type,
            "depends_on",
            des_id,
            "security.disk-encryption-set",
        );
    }

    // 14. L7 Workload -> Data-Plane dependencies (Key Vault, Storage, Databases, AI endpoints)
    for ptr in [
        "/keyVaultReferenceIdentity",
        "/configuration/registries/0/identity",
        "/storageAccountId",
        "/backupStorageAccountId",
        "/vaultUri",
    ] {
        if let Some(target_ref) = raw_props.pointer(ptr).and_then(Value::as_str) {
            push_unique_link(
                &mut out,
                &mut seen,
                from_id,
                from_type,
                "depends_on",
                target_ref,
                "data-plane.dependency",
            );
        }
    }
    if let Some(app_settings) = raw_props
        .pointer("/siteConfig/appSettings")
        .and_then(Value::as_array)
    {
        for kv in app_settings.iter().take(64) {
            if let Some(val) = kv.get("value").and_then(Value::as_str) {
                if is_valid_arm_resource_ref(val) {
                    push_unique_link(
                        &mut out,
                        &mut seen,
                        from_id,
                        from_type,
                        "depends_on",
                        val,
                        "data-plane.dependency",
                    );
                }
            }
        }
    }

    out
}

/// Extract the true ARM resource modification/creation timestamp for bitemporal `valid_from`
/// so `valid_from` reflects real event/effective time instead of always copying `recorded_at`.
#[must_use]
pub(super) fn extract_effective_valid_from_iso(envelope: &Value, fallback_now_iso: &str) -> String {
    for ptr in [
        "/properties/properties/changedTime",
        "/properties/properties/systemData/lastModifiedAt",
        "/properties/properties/timeModified",
        "/properties/properties/createdTime",
        "/properties/properties/systemData/createdAt",
        "/properties/changedTime",
        "/properties/createdTime",
    ] {
        if let Some(ts) = envelope.pointer(ptr).and_then(Value::as_str) {
            let tr = ts.trim();
            if tr.len() >= 19
                && tr.len() <= 40
                && tr.as_bytes()[4] == b'-'
                && tr.as_bytes()[7] == b'-'
                && !tr.chars().any(|c| c.is_control() || matches!(c, '\'' | ';' | '\\'))
            {
                return tr.to_string();
            }
        }
    }
    fallback_now_iso.to_string()
}

/// Derive observed protective guards (`unless_inhibitors`) directly from a projected resource's
/// ARM properties so `ontology_topology_bitemporal` carries real causal inhibitors.
#[must_use]
pub(super) fn extract_observed_unless_inhibitors(envelope: &Value) -> Vec<String> {
    let mut guards = BTreeSet::new();
    let inner = envelope
        .pointer("/properties/properties")
        .or_else(|| envelope.get("properties"))
        .unwrap_or(&Value::Null);
    if inner.pointer("/networkSecurityGroup/id").and_then(Value::as_str).is_some() {
        guards.insert(String::from("zero_trust_nsg_guard"));
    }
    if inner
        .get("privateEndpointConnections")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty())
    {
        guards.insert(String::from("private_endpoint_isolation"));
    }
    if inner
        .get("publicNetworkAccess")
        .and_then(Value::as_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("Disabled"))
    {
        guards.insert(String::from("public_network_disabled"));
    }
    if inner
        .get("enableSoftDelete")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || inner
            .get("enablePurgeProtection")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        guards.insert(String::from("soft_delete_and_purge_guard"));
    }
    if inner.pointer("/autoScaleSettings").is_some()
        || inner
            .pointer("/agentPoolProfiles/0/enableAutoScaling")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        guards.insert(String::from("azure_capacity_watermark_and_autoscale_guard"));
    }
    if inner.pointer("/probes").and_then(Value::as_array).is_some_and(|a| !a.is_empty())
        || inner.pointer("/healthCheckPath").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
    {
        guards.insert(String::from("azure_health_probe_and_availability_alert"));
    }
    if inner
        .pointer("/workspaceResourceId")
        .or_else(|| inner.pointer("/WorkspaceResourceId"))
        .and_then(Value::as_str)
        .is_some()
    {
        guards.insert(String::from("azure_diagnostic_settings_and_telemetry_watchdog"));
    }
    guards.into_iter().collect()
}

/// Extract topology links (`attached_to` NSG, `depends_on` RouteTable / NAT Gateway) for a nested VNet Subnet.
pub(super) fn extract_subnet_topology_links(
    subnet_props: &Value,
    subnet_neutral_id: &str,
) -> Vec<ProjectedLink> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();
    if let Some(nsg_id) = subnet_props
        .pointer("/networkSecurityGroup/id")
        .and_then(Value::as_str)
    {
        push_unique_link(
            &mut out,
            &mut seen,
            subnet_neutral_id,
            "network.subnet",
            "attached_to",
            nsg_id,
            "network.nsg",
        );
    }
    if let Some(rt_id) = subnet_props
        .pointer("/routeTable/id")
        .and_then(Value::as_str)
    {
        push_unique_link(
            &mut out,
            &mut seen,
            subnet_neutral_id,
            "network.subnet",
            "routes_to",
            rt_id,
            "network.route-table",
        );
    }
    if let Some(nat_id) = subnet_props
        .pointer("/natGateway/id")
        .and_then(Value::as_str)
    {
        push_unique_link(
            &mut out,
            &mut seen,
            subnet_neutral_id,
            "network.subnet",
            "depends_on",
            nat_id,
            "network.nat-gateway",
        );
    }
    out
}

/// Discover all Enabled subscriptions across paginated ARM `nextLink` responses.
pub(super) async fn discover_enabled_subscriptions(
    arm_base: &str,
    token: &str,
    allow_loopback_test: bool,
) -> Result<Vec<String>, String> {
    let mut url = format!("{arm_base}/subscriptions?api-version=2022-12-01");
    let mut subs = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for _ in 0..ARM_LIST_MAX_PAGES {
        let json = send_arm_json(Method::GET, &url, token, None).await?;
        if let Some(items) = json.get("value").and_then(Value::as_array) {
            for item in items {
                let state = item.get("state").and_then(Value::as_str).unwrap_or("");
                let sub_id = item
                    .get("subscriptionId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if state.eq_ignore_ascii_case("Enabled")
                    && !sub_id.is_empty()
                    && seen.insert(sub_id.to_ascii_lowercase())
                {
                    subs.push(String::from(sub_id));
                }
            }
        }
        let next = json
            .get("nextLink")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match next {
            None => break,
            Some(next_url) => {
                url = validate_arm_next_link(next_url, allow_loopback_test)?;
            }
        }
    }
    Ok(subs)
}

pub(super) fn resolve_arg_max_pages() -> usize {
    fdai_contracts::runtime_settings::var("FDAI_ARG_MAX_PAGES")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or(128, |n| n.clamp(ARG_MAX_PAGES, 1_000))
}

/// Paginated ARG query honoring Azure Resource Graph's 1,000-subscription batch limit.
pub(super) async fn query_arg_paginated(
    arm_base: &str,
    token: &str,
    subscriptions: &[String],
    kql: &str,
) -> Result<ArgQueryPageResult, String> {
    query_arg_pages(arm_base, token, subscriptions, kql, |_, _| {}).await
}

/// [`query_arg_paginated`] that also reports the rows of every page, and the total number of rows
/// when Azure names it.
pub(super) async fn query_arg_pages(
    arm_base: &str,
    token: &str,
    subscriptions: &[String],
    kql: &str,
    on_page: impl Fn(usize, Option<usize>),
) -> Result<ArgQueryPageResult, String> {
    const ARG_MAX_SUBS_PER_BATCH: usize = 1_000;
    let max_pages = resolve_arg_max_pages();
    let url = format!("{arm_base}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01");
    let mut all_rows = Vec::new();
    let mut all_complete = true;
    let mut saw_result_truncated = false;
    let mut constraints: Vec<ObserverFailure> = Vec::new();

    for sub_chunk in subscriptions.chunks(ARG_MAX_SUBS_PER_BATCH) {
        let mut skip_token: Option<String> = None;
        let mut chunk_complete = false;
        let mut stopped_by = FailureKind::PageCap;

        for _ in 0..max_pages {
            let mut options = json!({
                "resultFormat": "objectArray",
                "$top": ARG_PAGE_SIZE,
            });
            if let Some(st) = &skip_token {
                if let Some(obj) = options.as_object_mut() {
                    obj.insert(String::from("$skipToken"), Value::String(st.clone()));
                }
            }
            let body = json!({
                "subscriptions": sub_chunk,
                "query": kql,
                "options": options,
            });
            let resp = send_arm_json(Method::POST, &url, token, Some(body))
                .await
                .map_err(|err| format!("{RESOURCE_GRAPH_ERROR_PREFIX}{err}"))?;
            let Some(arr) = resp.get("data").and_then(Value::as_array) else {
                stopped_by = FailureKind::MalformedResponse;
                break;
            };
            // More than one batch of subscriptions has no common total.
            let total = resp["totalRecords"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|_| subscriptions.len() <= ARG_MAX_SUBS_PER_BATCH);
            on_page(arr.len(), total);
            all_rows.extend(arr.iter().cloned());
            let result_truncated = resp.get("resultTruncated").is_some_and(|v| {
                v.as_bool() == Some(true)
                    || v.as_str().is_some_and(|s| s.eq_ignore_ascii_case("true"))
            });
            let next_skip = resp
                .get("$skipToken")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            if next_skip.is_none() {
                if result_truncated {
                    saw_result_truncated = true;
                    stopped_by = FailureKind::ResultTruncated;
                    chunk_complete = false;
                } else {
                    chunk_complete = true;
                }
                break;
            }
            skip_token = next_skip;
        }
        all_complete &= chunk_complete;
        if !chunk_complete {
            push_unique(
                &mut constraints,
                ObserverFailure::new(FailureSource::ResourceGraph, stopped_by),
            );
        }
    }

    if !all_complete {
        let reason_tag = if saw_result_truncated {
            "resultTruncated=true without $skipToken"
        } else if constraints
            .iter()
            .any(|c| c.kind == FailureKind::MalformedResponse)
        {
            "malformed response"
        } else {
            "max_pages cap reached"
        };
        let alert = crate::realtime_admin_alert_bridge::AdminAlertSignal {
            dedup_key: format!(
                "arg-inventory:incomplete:subs-{}:trunc-{}",
                subscriptions.len(),
                saw_result_truncated
            ),
            source: String::from("azure_inventory_observer"),
            severity: String::from("high"),
            scope: String::from("multi-subscription"),
            title: format!(
                "ARG inventory query incomplete ({reason_tag}) across {} subscriptions",
                subscriptions.len()
            ),
            body: format!(
                "Collected {} rows before stopping ({reason_tag}, FDAI_ARG_MAX_PAGES={max_pages}); tombstones are suppressed for this lane to prevent data loss.",
                all_rows.len()
            ),
            korean: Some((
                String::from("Azure 리소스 조회가 끝까지 되지 않았습니다"),
                format!("구독 {}개에서 {}개를 읽고 멈췄습니다 ({reason_tag}). 빠진 리소스를 삭제로 처리하지 않습니다.", subscriptions.len(), all_rows.len()),
            )),
            recommended_action: String::from("raise_fdai_arg_max_pages_and_verify_completeness"),
            requires_hil_approval: false,
        };
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&[alert]);
    }

    Ok(ArgQueryPageResult {
        rows: all_rows,
        complete: all_complete,
        constraints,
    })
}
