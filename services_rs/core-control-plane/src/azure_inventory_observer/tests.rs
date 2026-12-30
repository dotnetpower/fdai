// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use super::cycle_lock::{restarts_deep_interval, CYCLE_LOCK_LOST_REASON};
use super::outcome::STATE_STORE_ERROR_PREFIX;

#[test]
fn arm_url_allowlist_blocks_non_arm_endpoints() {
    assert_eq!(
        validate_arm_base_url("https://management.azure.com/", false),
        Ok(String::from("https://management.azure.com"))
    );
    assert!(validate_arm_base_url("https://evil.example.com", false).is_err());
    assert!(validate_arm_base_url("http://127.0.0.1:18080", false).is_err());
    assert!(validate_arm_base_url("http://127.0.0.1:18080", true).is_ok());

    assert!(validate_arm_next_link(
        "https://management.azure.com/subscriptions/abc/resourcegroups?api-version=2021-04-01&$skiptoken=xyz",
        false
    ).is_ok());
    assert!(validate_arm_next_link("https://evil.example.com/next", false).is_err());
    assert!(validate_arm_next_link("http://127.0.0.1:18080/next", false).is_err());
    assert!(validate_arm_next_link("http://127.0.0.1:18080/next", true).is_ok());
}

#[test]
fn arm_urls_reject_local_lookalike_hosts_in_test_mode() {
    let url = "http://127.0.0.1:80@evil.example/next";
    assert!(validate_arm_base_url(url, true).is_err());
    assert!(validate_arm_next_link(url, true).is_err());
}

#[test]
fn neutral_id_and_parent_match_canonical_projection_contract() {
    let sub = "00000000-1111-2222-3333-444444444444";
    let scope = scope_prefix_for_subscription(sub);
    assert!(scope.starts_with("scope-"));
    assert_eq!(scope.len(), "scope-".len() + 16);

    let rg_arm = format!("/subscriptions/{sub}/resourceGroups/My-Sample-RG");
    assert_eq!(to_neutral_id(&rg_arm), format!("{scope}/resource-group/my-sample-rg"));
    assert_eq!(parent_neutral_id(&rg_arm), Some(scope.clone()));

    let vm_arm = format!(
        "/subscriptions/{sub}/resourceGroups/My-Sample-RG/providers/Microsoft.Compute/virtualMachines/vm-01"
    );
    assert_eq!(
        to_neutral_id(&vm_arm),
        format!("{scope}/resource-group/my-sample-rg/providers/microsoft.compute/virtualmachines/vm-01")
    );
    assert_eq!(
        parent_neutral_id(&vm_arm),
        Some(format!("{scope}/resource-group/my-sample-rg"))
    );

    let sub_arm = format!("/subscriptions/{sub}");
    assert_eq!(to_neutral_id(&sub_arm), scope);
    assert_eq!(parent_neutral_id(&sub_arm), None);
}

#[test]
fn resource_type_catalog_maps_official_arm_types_and_kinds() {
    assert_eq!(
        resolve_neutral_resource_type("microsoft.resources/subscriptions/resourcegroups", ""),
        "resource-group"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Resources/subscriptions", ""),
        "subscription"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Compute/virtualMachines", ""),
        "compute.vm"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Network/virtualNetworks", ""),
        "network.vnet"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Web/sites", "functionapp,linux"),
        "compute.function"
    );
    assert_eq!(
        resolve_neutral_resource_type("Microsoft.Web/sites", "app,linux"),
        "compute.web-app"
    );
}

#[test]
fn project_arg_row_emits_resource_group_and_nested_vnet_subnets() {
    let sub = "00000000-1111-2222-3333-444444444444";
    let rg_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
        "name": "rg-demo",
        "type": "microsoft.resources/subscriptions/resourcegroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "properties": { "provisioningState": "Succeeded" },
        "tags": { "env": "dev" }
    });
    let (rg_recs, rg_links) = project_arg_row(&rg_row);
    assert_eq!(rg_recs.len(), 1);
    assert_eq!(rg_recs[0].neutral_type, "resource-group");
    assert_eq!(rg_recs[0].envelope_json["type"], "resource-group");
    assert_eq!(
        rg_recs[0].envelope_json["properties"]["providerType"],
        "Microsoft.Resources/resourceGroups"
    );
    assert_eq!(rg_links.len(), 1);
    assert_eq!(rg_links[0].link_type, "contains");
    assert_eq!(rg_links[0].from_type, "subscription");

    let vnet_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main"),
        "name": "vnet-main",
        "type": "microsoft.network/virtualnetworks",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "subnets": [
                {
                    "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main/subnets/snet-app"),
                    "name": "snet-app",
                    "properties": { "provisioningState": "Succeeded" }
                }
            ]
        }
    });
    let (vnet_recs, vnet_links) = project_arg_row(&vnet_row);
    assert_eq!(vnet_recs.len(), 2);
    assert_eq!(vnet_recs[0].neutral_type, "network.vnet");
    assert_eq!(vnet_recs[1].neutral_type, "network.subnet");
    assert_eq!(vnet_links.len(), 2);
    assert_eq!(vnet_links[1].from_type, "network.vnet");
    assert_eq!(vnet_links[1].to_type, "network.subnet");
}

#[test]
fn fingerprint_stays_stable_when_unchanged_and_changes_on_tag_or_location_edit() {
    let sub = "00000000-1111-2222-3333-444444444444";
    let rg_a = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
        "name": "rg-demo",
        "type": "microsoft.resources/subscriptions/resourcegroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "properties": { "provisioningState": "Succeeded" }
    });
    let (recs_a, _) = project_arg_row(&rg_a);
    let fp_from_existing = existing_row_fingerprint(&recs_a[0].envelope_json);
    assert_eq!(recs_a[0].compare_fingerprint, fp_from_existing);

    let rg_b = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo"),
        "name": "rg-demo",
        "type": "microsoft.resources/subscriptions/resourcegroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "properties": { "provisioningState": "Succeeded" },
        "tags": { "owner": "ops" }
    });
    let (recs_b, _) = project_arg_row(&rg_b);
    assert_ne!(recs_a[0].compare_fingerprint, recs_b[0].compare_fingerprint);

    // HOLE-02: internal ARM properties mutation MUST change fingerprint even if tags & state stay identical
    let nsg_a = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/networkSecurityGroups/nsg-app"),
        "name": "nsg-app",
        "type": "microsoft.network/networksecuritygroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "securityRules": [{"name": "deny-ssh", "properties": {"access": "Deny", "destinationPortRange": "22"}}]
        }
    });
    let nsg_b = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/networkSecurityGroups/nsg-app"),
        "name": "nsg-app",
        "type": "microsoft.network/networksecuritygroups",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "securityRules": [{"name": "allow-ssh", "properties": {"access": "Allow", "destinationPortRange": "22"}}]
        }
    });
    let (na, _) = project_arg_row(&nsg_a);
    let (nb, _) = project_arg_row(&nsg_b);
    assert_eq!(na[0].compare_fingerprint, existing_row_fingerprint(&na[0].envelope_json));
    assert_ne!(na[0].compare_fingerprint, nb[0].compare_fingerprint);
}

#[test]
fn project_arg_row_distills_cross_resource_topology_links_beyond_contains() {
    let sub = "00000000-1111-2222-3333-444444444444";
    let nsg_id = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/networkSecurityGroups/nsg-aks");
    let rt_id = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/routeTables/rt-aks");
    let peer_vnet = format!("/subscriptions/{sub}/resourceGroups/rg-hub/providers/Microsoft.Network/virtualNetworks/vnet-hub");
    let snet_id = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main/subnets/snet-aks");

    let vnet_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/virtualNetworks/vnet-main"),
        "name": "vnet-main",
        "type": "microsoft.network/virtualnetworks",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "virtualNetworkPeerings": [
                { "name": "to-hub", "properties": { "remoteVirtualNetwork": { "id": peer_vnet } } }
            ],
            "subnets": [
                {
                    "id": snet_id,
                    "name": "snet-aks",
                    "properties": {
                        "provisioningState": "Succeeded",
                        "networkSecurityGroup": { "id": nsg_id },
                        "routeTable": { "id": rt_id }
                    }
                }
            ]
        }
    });
    let (_recs, links) = project_arg_row(&vnet_row);
    assert!(links.iter().any(|l| l.link_type == "peered_with" && l.to_id == to_neutral_id(&peer_vnet)));
    assert!(links.iter().any(|l| l.link_type == "attached_to" && l.from_id == to_neutral_id(&snet_id) && l.to_id == to_neutral_id(&nsg_id)));
    assert!(links.iter().any(|l| l.link_type == "routes_to" && l.from_id == to_neutral_id(&snet_id) && l.to_id == to_neutral_id(&rt_id)));

    let pe_target = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.DBforPostgreSQL/flexibleServers/pg-orders");
    let pe_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/privateEndpoints/pe-pg"),
        "name": "pe-pg",
        "type": "microsoft.network/privateendpoints",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "subnet": { "id": snet_id },
            "privateLinkServiceConnections": [
                { "name": "conn1", "properties": { "privateLinkServiceId": pe_target } }
            ]
        }
    });
    let (_pe_recs, pe_links) = project_arg_row(&pe_row);
    assert!(pe_links.iter().any(|l| l.link_type == "attached_to" && l.to_id == to_neutral_id(&snet_id)));
    assert!(pe_links.iter().any(|l| l.link_type == "attached_to" && l.to_id == to_neutral_id(&pe_target)));

    // OPT-03: PaaS VNet Service Endpoint, Firewall/AppGw/LB, Log Analytics, and Subnet -> NAT Gateway
    let nat_id = format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Network/natGateways/nat-egress");
    let law_id = format!("/subscriptions/{sub}/resourceGroups/rg-ops/providers/Microsoft.OperationalInsights/workspaces/law-central");
    let stg_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Storage/storageAccounts/stgprod01"),
        "name": "stgprod01",
        "type": "microsoft.storage/storageaccounts",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "provisioningState": "Succeeded",
            "networkAcls": {
                "virtualNetworkRules": [{ "id": snet_id }]
            }
        }
    });
    let (_, stg_links) = project_arg_row(&stg_row);
    assert!(stg_links.iter().any(|l| l.link_type == "depends_on" && l.to_id == to_neutral_id(&snet_id)));

    let appi_row = json!({
        "id": format!("/subscriptions/{sub}/resourceGroups/rg-demo/providers/Microsoft.Insights/components/appi-web"),
        "name": "appi-web",
        "type": "microsoft.insights/components",
        "location": "koreacentral",
        "subscriptionId": sub,
        "resourceGroup": "rg-demo",
        "properties": {
            "WorkspaceResourceId": law_id
        }
    });
    let (_, appi_links) = project_arg_row(&appi_row);
    assert!(appi_links.iter().any(|l| l.link_type == "emits_to" && l.to_id == to_neutral_id(&law_id)));

    let nat_subnet_links = extract_subnet_topology_links(&json!({ "natGateway": { "id": nat_id } }), &to_neutral_id(&snet_id));
    assert!(nat_subnet_links.iter().any(|l| l.link_type == "depends_on" && l.to_id == to_neutral_id(&nat_id)));
}

#[test]
fn bitemporal_valid_from_and_observed_inhibitors_distill_real_arm_properties() {
    let env = json!({
        "properties": {
            "properties": {
                "changedTime": "2026-12-08T11:22:33Z",
                "networkSecurityGroup": { "id": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/nsg-1" },
                "publicNetworkAccess": "Disabled",
                "enableSoftDelete": true,
                "privateEndpointConnections": [{ "id": "pe-1" }],
                "workspaceResourceId": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.OperationalInsights/workspaces/law-1"
            }
        }
    });
    assert_eq!(
        extract_effective_valid_from_iso(&env, "2026-12-09T00:00:00Z"),
        "2026-12-08T11:22:33Z"
    );
    let inh = extract_observed_unless_inhibitors(&env);
    assert!(inh.iter().any(|g| g == "zero_trust_nsg_guard"));
    assert!(inh.iter().any(|g| g == "private_endpoint_isolation"));
    assert!(inh.iter().any(|g| g == "public_network_disabled"));
    assert!(inh.iter().any(|g| g == "soft_delete_and_purge_guard"));
    assert!(inh.iter().any(|g| g == "azure_diagnostic_settings_and_telemetry_watchdog"));
}

#[test]
fn parse_saved_azure_scope_extracts_all_unique_subscriptions_and_honors_disconnect() {
    let payload = r#"{
        "version": 1,
        "scopes": [
            {"subscriptionId": "00000000-0000-0000-0000-00000000a060", "mode": "all"},
            {"subscriptionId": "00000000-0000-0000-0000-00000000A070", "mode": "all"},
            {"subscriptionId": "00000000-0000-0000-0000-00000000a070", "mode": "all"},
            {"subscriptionId": "bad;injection", "mode": "all"}
        ]
    }"#;
    let subs = parse_saved_azure_scope_subscription_ids(payload);
    assert_eq!(subs.len(), 2);
    assert_eq!(subs[0], "00000000-0000-0000-0000-00000000a060");
    assert_eq!(subs[1], "00000000-0000-0000-0000-00000000A070");

    let disconnected = r#"{"version": 1, "disconnected": true, "scopes": [{"subscriptionId": "00000000-0000-0000-0000-00000000a060"}]}"#;
    assert!(parse_saved_azure_scope_subscription_ids(disconnected).is_empty());
}

use super::outcome::{
    merge_terminal_receipts, FailureKind, FailureSource, ObserverFailure, TerminalOutcome,
    CAMPAIGN_STATE_KEY, MAX_TERMINAL_RECEIPTS,
};
use fdai_http_runtime::axum::{self, response::IntoResponse};
use fdai_http_runtime::serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const PRIVATE_BODY: &str =
    r#"{"error":{"code":"AuthorizationFailed","message":"raw-body-marker 00000000-0000-0000-0000-000000000042"}}"#;

#[test]
fn failure_reason_codes_name_source_kind_and_http_status() {
    let cases: &[(&str, &str)] = &[
        ("ARM HTTP 401 Unauthorized: {}", "arm_unauthorized (http 401)"),
        ("ARM HTTP 403 Forbidden: {}", "arm_forbidden (http 403)"),
        ("resource_graph: ARM HTTP 403 Forbidden: {}", "resource_graph_subscription_denied (http 403)"),
        ("ARM HTTP 404 Not Found: SubscriptionNotFound", "arm_subscription_denied (http 404)"),
        ("ARM HTTP 409 Conflict: MissingSubscriptionRegistration", "arm_provider_not_registered (http 409)"),
        ("ARM HTTP 429 Too Many Requests: id 401 403", "arm_throttled (http 429)"),
        ("ARM HTTP 504 Gateway Timeout: {}", "arm_timeout (http 504)"),
        ("ARM HTTP 500 Internal Server Error: {}", "arm_server_error (http 500)"),
        ("ARM HTTP 400 Bad Request: {}", "arm_request_rejected (http 400)"),
        ("resource_graph: ARM request timed out", "resource_graph_timeout"),
        ("ARM response body timed out", "arm_timeout"),
        ("ARM request failed: connection refused", "arm_transport"),
        ("ARM response read error: reset", "arm_transport"),
        ("resource_graph: ARM JSON decode error: eof", "resource_graph_malformed_response"),
        ("ARM nextLink rejected: origin", "arm_next_link_rejected"),
        ("no enabled Azure subscriptions discovered for current identity", "arm_no_subscriptions"),
        ("identity: token endpoint refused", "identity_unavailable"),
        ("state_store: connection reset", "state_store_unavailable"),
        ("something else 403", "observer_unclassified"),
    ];
    for (error, expected) in cases {
        assert_eq!(ObserverFailure::classify(error).summary(), *expected, "{error}");
    }
    assert!(!ObserverFailure::classify("resource_graph: ARM HTTP 429 x: 403").permits_arm_fallback());
    assert!(!ObserverFailure::classify("ARM HTTP 403 Forbidden: {}").permits_arm_fallback());
}

#[test]
fn healthy_cycles_never_evict_failure_receipts() {
    let mut state = merge_terminal_receipts(
        None,
        json!({"status": "degraded"}),
        TerminalOutcome::Failure,
        json!({"seq": "failed"}),
    );
    for seq in 0..=MAX_TERMINAL_RECEIPTS {
        state = merge_terminal_receipts(
            Some(&state),
            json!({"status": "healthy"}),
            TerminalOutcome::Success,
            json!({"seq": seq}),
        );
    }
    assert_eq!(state["status"], "healthy");
    assert_eq!(state["terminal_receipts"]["failure"], json!([{"seq": "failed"}]));
    let success = state["terminal_receipts"]["success"].as_array().map(Vec::len);
    assert_eq!(success, Some(MAX_TERMINAL_RECEIPTS));
    assert_eq!(state["terminal_receipts"]["success"][0]["seq"], MAX_TERMINAL_RECEIPTS);
}

pub(super) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Loopback ARM whose reply depends on the request path. `{base}` in a body is the server origin.
pub(super) async fn mock_arm(
    reply: impl Fn(&str) -> (u16, String) + Clone + Send + Sync + 'static,
) -> TestResult<String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let origin = base.clone();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let (status, body) = reply(uri.path());
        let body = body.replace("{base}", &origin);
        let status = axum::http::StatusCode::from_u16(status)
            .unwrap_or(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
        async move { (status, body).into_response() }
    });
    tokio::spawn(async move { axum::serve(listener, app).await });
    Ok(base)
}

#[derive(Default)]
struct MockState {
    statements: Vec<String>,
    campaign: Option<String>,
}

fn locked(state: &Mutex<MockState>) -> MutexGuard<'_, MockState> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Just enough PostgreSQL: every query is empty except the stored campaign value.
async fn mock_postgres() -> TestResult<(String, Arc<Mutex<MockState>>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let dsn = format!("postgres://test@{}/test?sslmode=disable", listener.local_addr()?);
    let state = Arc::new(Mutex::new(MockState::default()));
    let shared = Arc::clone(&state);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let length = socket.read_i32().await?;
                let mut startup = vec![0; length as usize - 4];
                socket.read_exact(&mut startup).await?;
                socket.write_all(b"R\0\0\0\x08\0\0\0\0Z\0\0\0\x05I").await?;
                while socket.read_u8().await? == b'Q' {
                    let length = socket.read_i32().await?;
                    let mut payload = vec![0; length as usize - 4];
                    socket.read_exact(&mut payload).await?;
                    let sql = String::from_utf8_lossy(&payload).trim_end_matches('\0').to_string();
                    let reply = mock_reply(&mut locked(&shared), sql);
                    socket.write_all(&reply).await?;
                }
                Ok::<(), std::io::Error>(())
            });
        }
    });
    Ok((dsn, state))
}

fn mock_reply(state: &mut MockState, sql: String) -> Vec<u8> {
    let mut reply = Vec::new();
    let mut frame = |tag: u8, body: &[u8]| {
        reply.push(tag);
        reply.extend((body.len() as i32 + 4).to_be_bytes());
        reply.extend(body);
    };
    if sql.starts_with("SELECT value::text FROM state_kv") && sql.contains(CAMPAIGN_STATE_KEY) {
        if let Some(value) = &state.campaign {
            frame(b'T', b"\0\x01value\0\0\0\0\0\0\0\0\0\0\x19\xff\xff\xff\xff\xff\xff\0\0");
            let mut row = vec![0, 1];
            row.extend((value.len() as i32).to_be_bytes());
            row.extend(value.as_bytes());
            frame(b'D', &row);
        }
    }
    if sql.starts_with("SELECT pg_try_advisory_lock") || sql.contains("FROM pg_locks") {
        frame(b'T', b"\0\x01value\0\0\0\0\0\0\0\0\0\0\x10\0\x01\xff\xff\xff\xff\0\0");
        frame(b'D', b"\0\x01\0\0\0\x01t");
    }
    if sql.starts_with("INSERT INTO state_kv") {
        let literal = sql
            .split_once(&format!("'{CAMPAIGN_STATE_KEY}', "))
            .and_then(|(_, rest)| rest.split_once("::jsonb"))
            .map(|(literal, _)| literal.trim_start_matches('E'));
        if let Some(literal) = literal {
            state.campaign = Some(literal[1..literal.len() - 1].replace("''", "'"));
        }
    }
    state.statements.push(sql);
    frame(b'C', b"OK\0");
    frame(b'Z', b"I");
    reply
}

pub(super) async fn loopback_observer(arm: String, dsn: String) -> TestResult<AzureInventoryObserverState> {
    let state = AzureInventoryObserverState::new(ObserverConfig {
        enabled: true,
        database_url: Some(dsn),
        subscription_ids: vec![String::from("sub-test")],
        fast_interval_secs: 30,
        interval_secs: 60,
        arm_base_url: arm,
        allow_loopback_test: true,
    });
    *state.token_cache.write().await = Some(CachedArmToken {
        token: String::from("test-token"),
        use_until: Instant::now() + Duration::from_secs(600),
    });
    // Hold the 403 token refresh in cooldown so no identity endpoint is contacted.
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    state.last_403_refresh_epoch_secs.store(now, Ordering::SeqCst);
    Ok(state)
}

fn campaign(state: &Mutex<MockState>) -> TestResult<Value> {
    let raw = locked(state).campaign.clone().ok_or("no campaign state was written")?;
    Ok(fdai_http_runtime::serde_json::from_str(&raw)?)
}

#[tokio::test]
async fn later_success_keeps_the_secret_free_failure_receipt() -> TestResult {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let arm = mock_arm(move |path| {
        // The first cycle makes two listing calls and both are denied. The names and sizes that
        // the first discovery shows are other calls.
        let listing = path.starts_with("/subscriptions/");
        if listing && calls.fetch_add(1, Ordering::SeqCst) < 2 {
            (403, String::from(PRIVATE_BODY))
        } else {
            (200, String::from(r#"{"value":[]}"#))
        }
    })
    .await?;
    let (dsn, database) = mock_postgres().await?;
    let observer = loopback_observer(arm, dsn).await?;

    let error = observer.run_fast_sync_once().await.err();
    assert_eq!(error.as_deref(), Some("arm_forbidden (http 403)"));
    assert_eq!(observer.snapshot.read().await.last_error, error);
    let failed = campaign(&database)?;
    assert_eq!(failed["reason_codes"], json!(["arm_forbidden"]));
    assert_eq!(failed["error"], "arm_forbidden (http 403)");

    observer.run_fast_sync_once().await?;
    let healthy = campaign(&database)?;
    assert_eq!(healthy["status"], "healthy");
    assert_eq!(healthy["terminal_receipts"]["success"][0]["lane"], "arm-fast");
    assert_eq!(
        healthy["terminal_receipts"]["failure"][0]["failures"][0],
        json!({"code": "arm_forbidden", "source": "arm", "kind": "forbidden", "http_status": 403})
    );

    for sql in &locked(&database).statements {
        assert!(!sql.contains("raw-body-marker") && !sql.contains("000000000042"), "{sql}");
    }
    Ok(())
}

#[tokio::test]
async fn incomplete_arm_fallback_records_why_it_was_not_promoted() -> TestResult {
    let arm = mock_arm(|path| {
        if path.contains("Microsoft.ResourceGraph") {
            (403, String::from(PRIVATE_BODY))
        } else if path.ends_with("/resources") {
            (200, String::from(r#"{"value":[],"nextLink":"{base}/subscriptions/sub-test/resources"}"#))
        } else {
            (200, String::from(r#"{"value":[]}"#))
        }
    })
    .await?;
    let (dsn, database) = mock_postgres().await?;

    loopback_observer(arm, dsn).await?.run_sync_once().await?;

    let state = campaign(&database)?;
    assert_eq!(state["status"], "partial");
    assert_eq!(
        state["reason_codes"],
        json!(["arm_page_cap", "inventory_resources_incomplete", "resource_graph_subscription_denied"])
    );
    assert_eq!(state["fallback_from"]["http_status"], 403);
    assert_eq!(state["terminal_receipts"]["incomplete"][0]["reason_codes"], state["reason_codes"]);
    Ok(())
}

#[tokio::test]
async fn a_blocked_resource_graph_stays_visible_between_scans() -> TestResult {
    let blocked = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let denies = Arc::clone(&blocked);
    let arm = mock_arm(move |path| {
        if path.contains("Microsoft.ResourceGraph") {
            if denies.load(Ordering::SeqCst) {
                (403, String::from(PRIVATE_BODY))
            } else {
                (200, String::from(r#"{"data":[],"resultTruncated":"false"}"#))
            }
        } else {
            (200, String::from(r#"{"value":[]}"#))
        }
    })
    .await?;
    let (dsn, database) = mock_postgres().await?;
    let observer = loopback_observer(arm, dsn).await?;

    observer.run_sync_once().await?;
    for _ in 0..2 {
        let state = campaign(&database)?;
        assert_eq!(state["status"], "partial");
        assert_eq!(state["reason_codes"], json!(["resource_graph_subscription_denied"]));
        assert_eq!(state["deep_scan"]["status"], "fallback");
        observer.run_fast_sync_once().await?;
    }
    assert_eq!(campaign(&database)?["terminal_receipts"]["success"][0]["status"], "healthy");

    blocked.store(false, Ordering::SeqCst);
    observer.run_sync_once().await?;
    observer.run_fast_sync_once().await?;
    let state = campaign(&database)?;
    assert_eq!((&state["status"], &state["reason_codes"]), (&json!("healthy"), &json!([])));
    Ok(())
}

#[test]
fn a_stopped_cluster_its_node_pools_and_a_broken_peering_are_read() {
    let id = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.ContainerService/managedClusters/aks";
    let subnet = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/v/subnets/n";
    let cluster = |power: &str, provisioning: &str| {
        project_arg_row(&json!({
            "id": id, "name": "aks", "type": "microsoft.containerservice/managedclusters",
            "location": "example-region", "subscriptionId": "s", "resourceGroup": "rg",
            "properties": {
                "provisioningState": provisioning, "powerState": { "code": power },
                "agentPoolProfiles": [{ "name": "Pool1", "availabilityZones": ["1", "2"], "vnetSubnetID": subnet,
                    "provisioningState": "Succeeded", "powerState": { "code": power } }]
            }
        }))
    };
    let state = |rows: &[ProjectedResource], index: usize| {
        rows[index].envelope_json["properties"]["state"].as_str().unwrap_or("").to_string()
    };
    let (stopped, links) = cluster("Stopped", "Succeeded");
    assert_eq!((state(&stopped, 0), state(&stopped, 1)), (String::from("Stopped"), String::from("Stopped")));
    assert_eq!(state(&cluster("Running", "Failed").0, 0), "Failed");
    let pool = &stopped[1];
    assert_eq!(pool.neutral_type, "kubernetes-node-pool");
    assert_eq!(pool.neutral_id, to_neutral_id(&format!("{id}/agentPools/pool1")));
    assert_eq!(pool.parent_id.as_deref(), Some(stopped[0].neutral_id.as_str()));
    assert_eq!(pool.envelope_json["properties"]["properties"]["availabilityZones"], json!(["1", "2"]));
    let linked = |from: &str, link_type: &str, to: &str| {
        links.iter().any(|l| l.from_id == from && l.link_type == link_type && l.to_id == to)
    };
    assert!(linked(&stopped[0].neutral_id, "contains", &pool.neutral_id));
    assert!(linked(&pool.neutral_id, "attached_to", &to_neutral_id(subnet)));

    let peers = |state: &str| {
        let (_, links) = project_arg_row(&json!({
            "id": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/v",
            "name": "v", "type": "microsoft.network/virtualnetworks",
            "properties": { "virtualNetworkPeerings": [{ "properties": { "peeringState": state,
                "remoteVirtualNetwork": { "id": "/subscriptions/t/resourceGroups/rg/providers/Microsoft.Network/virtualNetworks/w" } } }] }
        }));
        links.iter().filter(|l| l.link_type == "peered_with").count()
    };
    assert_eq!((peers("Connected"), peers("Disconnected"), peers("Initiated")), (1, 0, 0));
}

#[test]
fn a_resource_too_large_to_store_is_not_changed_by_every_scan() {
    let row = |text: &str| {
        project_arg_row(&json!({
            "id": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.App/containerApps/a", "name": "a",
            "type": "microsoft.app/containerapps", "location": "example-region", "tags": { "k": "v" },
            "sku": { "name": "x" }, "identity": { "type": "SystemAssigned", "principalId": "p" },
            "properties": { "provisioningState": "Succeeded", "runningStatus": "Running", "text": text.repeat(70_000) }
        }))
        .0
        .remove(0)
    };
    let (one, other) = (row("x"), row("y"));
    assert_eq!(one.envelope_json["properties"]["_truncated"], true);
    assert_eq!(one.compare_fingerprint, existing_row_fingerprint(&one.envelope_json));
    assert_ne!(one.compare_fingerprint, other.compare_fingerprint);
}

#[tokio::test]
async fn pagination_limits_are_reported_as_incomplete() -> TestResult {
    let arm = mock_arm(|path| match path {
        "/endless" => (200, String::from(r#"{"value":[{}],"nextLink":"{base}/endless"}"#)),
        "/no-value" => (200, String::from("{}")),
        path if path.starts_with("/capped") => (200, String::from(r#"{"data":[],"$skipToken":"more"}"#)),
        path if path.starts_with("/truncated") => (200, String::from(r#"{"data":[],"resultTruncated":"true"}"#)),
        _ => (200, String::from("{}")),
    })
    .await?;
    let failure = |source, kind| vec![ObserverFailure::new(source, kind)];

    let capped = list_arm_paginated(&format!("{arm}/endless"), "t", true).await?;
    assert!(!capped.complete);
    assert_eq!(capped.rows.len(), ARM_LIST_MAX_PAGES);
    assert_eq!(capped.constraints, failure(FailureSource::Arm, FailureKind::PageCap));

    let malformed = list_arm_paginated(&format!("{arm}/no-value"), "t", true).await?;
    assert!(!malformed.complete);
    assert_eq!(malformed.constraints, failure(FailureSource::Arm, FailureKind::MalformedResponse));

    let subs = [String::from("sub-test")];
    for (base, kind) in [
        ("capped", FailureKind::PageCap),
        ("truncated", FailureKind::ResultTruncated),
        ("no-data", FailureKind::MalformedResponse),
    ] {
        let page = super::query_arg_paginated(&format!("{arm}/{base}"), "t", &subs, "q").await?;
        assert!(!page.complete, "{base}");
        assert_eq!(page.constraints, failure(FailureSource::ResourceGraph, kind), "{base}");
    }
    Ok(())
}

#[test]
fn a_skipped_deep_cycle_is_retried_on_the_next_tick() {
    let snapshot = InventoryObserverSnapshot::default;
    assert!(!restarts_deep_interval(&Ok(CycleOutcome::Skipped(snapshot()))));
    assert!(restarts_deep_interval(&Ok(CycleOutcome::Completed(snapshot()))));
    assert!(restarts_deep_interval(&Err(String::from("arm_forbidden"))));
}

#[test]
fn a_lost_cycle_lock_is_a_distinct_state_store_failure() {
    let lost = format!("{STATE_STORE_ERROR_PREFIX}{CYCLE_LOCK_LOST_REASON}");
    assert_eq!(ObserverFailure::classify(&lost).code(), "state_store_lock_lost");
    let other = format!("{STATE_STORE_ERROR_PREFIX}postgres read timeout");
    assert_eq!(ObserverFailure::classify(&other).code(), "state_store_unavailable");
}

#[tokio::test]
async fn an_unreachable_lock_database_stops_the_cycle_before_any_azure_call() -> TestResult {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let arm = mock_arm(move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
        (200, String::from(r#"{"value":[]}"#))
    })
    .await?;
    // A port that was just released refuses the connection.
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await?.local_addr()?;
    let observer =
        loopback_observer(arm, format!("postgres://test@{closed}/test?sslmode=disable")).await?;

    let error = observer.run_fast_sync_once().await.err();

    assert_eq!(error.as_deref(), Some("state_store_unavailable"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let snapshot = observer.snapshot.read().await;
    assert!(!snapshot.running);
    assert_eq!(snapshot.skipped_cycles, 0);
    Ok(())
}

#[tokio::test]
async fn a_token_that_ran_out_is_not_used_again() -> TestResult {
    let state = loopback_observer(String::from("http://127.0.0.1:9"), String::new()).await?;
    assert_eq!(state.acquire_cached_arm_token(false).await?, "test-token");
    if let Some(cached) = state.token_cache.write().await.as_mut() {
        cached.use_until = Instant::now();
    }
    // Whether or not this computer has an identity, the old token is gone.
    assert_ne!(state.acquire_cached_arm_token(false).await.ok().as_deref(), Some("test-token"));
    Ok(())
}
