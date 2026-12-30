// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_http_runtime::axum::body::to_bytes;

const HUB_SUB: &str = "22222222-2222-2222-2222-222222222222";
const SPOKE_SUB: &str = "11111111-1111-1111-1111-111111111111";

fn vnet_id(sub: &str, rg: &str, name: &str) -> String {
    format!("/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.Network/virtualNetworks/{name}")
}

fn vnet(sub: &str, rg: &str, name: &str, gateway: Value) -> Value {
    json!({"id": vnet_id(sub, rg, name), "name": name, "type": "microsoft.network/virtualnetworks",
        "location": "koreacentral", "sku": "", "hasGateway": gateway, "frontends": null, "rules": null, "firewallIps": null})
}

fn lb_id(name: &str) -> String {
    format!("/subscriptions/{HUB_SUB}/resourceGroups/rg-hub/providers/Microsoft.Network/loadBalancers/{name}")
}

fn frontend(lb: &str, name: &str, ip: &str, vnet: &str) -> Value {
    json!({"id": format!("{}/frontendIPConfigurations/{name}", lb_id(lb)), "name": name,
        "properties": {"privateIPAddress": ip, "subnet": {"id": format!("{vnet}/subnets/snet-appliance")}}})
}

fn rule(lb: &str, frontend: &str, protocol: &str, ports: (u64, u64)) -> Value {
    json!({"properties": {"protocol": protocol, "frontendPort": ports.0, "backendPort": ports.1,
        "frontendIPConfiguration": {"id": format!("{}/frontendIPConfigurations/{frontend}", lb_id(lb)).to_uppercase()}}})
}

fn load_balancer(name: &str, sku: &str, frontends: Vec<Value>, rules: Vec<Value>) -> Value {
    json!({"id": lb_id(name), "name": name, "type": "microsoft.network/loadbalancers", "location": "koreacentral",
        "sku": sku, "hasGateway": 0, "frontends": frontends, "rules": rules, "firewallIps": null})
}

fn firewall(sub: &str, name: &str, ip: &str, vnet: &str) -> Value {
    json!({"id": format!("/subscriptions/{sub}/resourceGroups/rg-hub/providers/Microsoft.Network/azureFirewalls/{name}"),
        "name": name, "type": "microsoft.network/azurefirewalls", "sku": "AZFW_VNet",
        "firewallIps": [{"properties": {"privateIPAddress": ip, "subnet": {"id": format!("{vnet}/subnets/AzureFirewallSubnet")}}}]})
}

fn subscriptions() -> Vec<Value> {
    vec![json!({"id": SPOKE_SUB, "name": "Spoke subscription"}), json!({"id": HUB_SUB, "name": "Hub subscription"})]
}

fn ips(rows: &[Value], vnet: &str) -> Vec<String> {
    next_hops(rows, vnet).into_iter().map(|h| h.ip).collect()
}

#[test]
fn load_balancer_needs_an_ha_ports_rule_on_the_same_frontend() {
    let hub = vnet_id(HUB_SUB, "rg-hub", "vnet-hub");
    let one = |sku: &str, protocol: &str, ports: (u64, u64)| {
        ips(&[load_balancer("lb", sku, vec![frontend("lb", "fe", "10.9.0.4", &hub)], vec![rule("lb", "fe", protocol, ports)])], &hub)
    };
    assert_eq!(one("Standard", "All", (0, 0)), ["10.9.0.4"]);
    assert!(one("Basic", "All", (0, 0)).is_empty());
    assert!(one("Standard", "Tcp", (0, 0)).is_empty());
    assert!(one("Standard", "All", (443, 0)).is_empty());
    assert!(one("Standard", "All", (0, 443)).is_empty());
    assert!(one("Standard", "Tcp", (80, 80)).is_empty());

    // The rule must belong to the frontend, and a frontend without any rule is not a next hop.
    let two = load_balancer(
        "lb",
        "Standard",
        vec![frontend("lb", "web", "10.9.0.5", &hub), frontend("lb", "appliance", "10.9.0.4", &hub)],
        vec![rule("lb", "web", "Tcp", (443, 443)), rule("lb", "appliance", "All", (0, 0))],
    );
    assert_eq!(ips(&[two], &hub), ["10.9.0.4"]);
    assert!(ips(&[load_balancer("lb", "Standard", vec![frontend("lb", "fe", "10.9.0.4", &hub)], vec![])], &hub).is_empty());

    // A missing port is not port 0.
    let mut partial = rule("lb", "fe", "All", (0, 0));
    partial["properties"].as_object_mut().unwrap().remove("backendPort");
    assert!(ips(&[load_balancer("lb", "Standard", vec![frontend("lb", "fe", "10.9.0.4", &hub)], vec![partial])], &hub).is_empty());

    // Another VNet, also one whose name only starts the same, and a public frontend.
    for other in ["vnet-hub2", "vnet-other"] {
        let fe = frontend("lb", "fe", "10.9.0.4", &vnet_id(HUB_SUB, "rg-hub", other));
        assert!(ips(&[load_balancer("lb", "Standard", vec![fe], vec![rule("lb", "fe", "All", (0, 0))])], &hub).is_empty());
    }
    let public = json!({"id": format!("{}/frontendIPConfigurations/fe", lb_id("lb")), "name": "fe", "properties": {"publicIPAddress": {"id": "x"}}});
    assert!(ips(&[load_balancer("lb", "Standard", vec![public], vec![rule("lb", "fe", "All", (0, 0))])], &hub).is_empty());
}

#[test]
fn firewall_is_a_next_hop_only_in_its_own_vnet() {
    let hub = vnet_id(HUB_SUB, "rg-hub", "vnet-hub");
    let rows = [firewall(HUB_SUB, "afw-hub", "10.9.1.4", &hub.to_uppercase())];
    assert_eq!(next_hops(&rows, &hub), [NextHop { ip: String::from("10.9.1.4"), kind: "firewall", name: String::from("afw-hub") }]);
    assert!(ips(&rows, &vnet_id(HUB_SUB, "rg-hub", "vnet-other")).is_empty());
    assert!(ips(&[firewall(SPOKE_SUB, "afw", "10.9.1.4", &hub)], &hub).is_empty());
    assert!(ips(&[firewall(HUB_SUB, "afw", "20.1.2.3", &hub)], &hub).is_empty());
}

#[test]
fn candidates_are_named_sorted_and_safe_to_deploy() {
    let hop_only = vnet_id(HUB_SUB, "rg-hub", "vnet-b-hop");
    let both = vnet_id(HUB_SUB, "rg-hub", "vnet-z-both");
    let mut lower = vnet(HUB_SUB, "rg-hub", "vnet-c-gateway", json!(true));
    lower["id"] = json!(lower["id"].as_str().unwrap().replace("resourceGroups", "resourcegroups").replace("virtualNetworks", "virtualnetworks"));
    let mut unsafe_id = vnet(HUB_SUB, "rg-hub", "vnet-x", json!(0));
    unsafe_id["id"] = json!(vnet_id(HUB_SUB, "rg hub;id", "vnet-x"));
    let rows = [
        vnet(SPOKE_SUB, "rg-app", "vnet-a-plain", json!(0)),
        vnet(HUB_SUB, "rg-hub", "vnet-b-hop", json!(0)),
        lower,
        vnet(HUB_SUB, "rg-hub", "vnet-z-both", json!(1)),
        unsafe_id,
        firewall(HUB_SUB, "afw-b", "10.8.0.4", &hop_only),
        firewall(HUB_SUB, "afw-z", "10.9.0.4", &both),
    ];
    let found = hub_candidates(&rows, &subscriptions());
    assert_eq!(found.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["vnet-z-both", "vnet-b-hop", "vnet-c-gateway", "vnet-a-plain"]);
    assert_eq!(found.iter().map(|v| v.has_gateway).collect::<Vec<_>>(), [true, false, true, false]);
    assert_eq!((found[0].subscription_name.as_str(), found[0].region.as_str()), ("Hub subscription", "koreacentral"));
    assert_eq!(found[2].id, vnet_id(HUB_SUB, "rg-hub", "vnet-c-gateway"));
    for v in &found {
        let hop = v.next_hops.first().map_or("10.0.0.4", |h| h.ip.as_str());
        assert!(EgressProfile::parse(Some("udr"), Some(&v.id), Some(hop)).is_ok(), "{}", v.id);
    }
}

#[test]
fn hub_lists_its_own_and_its_peers_ranges() {
    let mut hub = vnet(HUB_SUB, "rg-hub", "vnet-hub", json!(1));
    hub["prefixes"] = json!(["10.72.0.0/24"]);
    hub["peerings"] = json!([{"properties": {"remoteVirtualNetwork": {"id": vnet_id(SPOKE_SUB, "rg-a", "vnet-a")},
        "remoteAddressSpace": {"addressPrefixes": ["10.157.201.0/24", "10.157.202.0/24"]}}}]);
    let found = hub_candidates(&[hub, vnet(HUB_SUB, "rg-hub", "vnet-plain", json!(0))], &subscriptions());
    let ranges: Vec<_> = found[0].used_ranges.iter().map(|r| (r.cidr.as_str(), r.vnet.as_str())).collect();
    assert_eq!(ranges, [("10.72.0.0/24", "vnet-hub"), ("10.157.201.0/24", "vnet-a"), ("10.157.202.0/24", "vnet-a")]);
    assert_eq!(found[0].used_ranges[1].vnet_id, vnet_id(SPOKE_SUB, "rg-a", "vnet-a"));
    assert!(found[1].used_ranges.is_empty(), "a row without address data still loads");
}

fn peering(name: &str, remote: &str, state: &str) -> Value {
    json!({"name": name, "properties": {"peeringState": state, "remoteVirtualNetwork": {"id": remote}}})
}

#[test]
fn hub_lists_both_sides_of_its_existing_peerings() {
    let hub_id = vnet_id(HUB_SUB, "rg-hub", "vnet-hub");
    let mut hub = vnet(HUB_SUB, "rg-hub", "vnet-hub", json!(1));
    let id = |name: &str| vnet_id(SPOKE_SUB, "rg-a", name);
    hub["peerings"] = json!([
        peering("hub_to_a", &id("vnet-a").to_uppercase(), "Connected"),
        peering("hub_to_b", &id("vnet-b"), "Initiated"),
        peering("hub_to_unread", &id("vnet-unread"), "Connected"),
        peering("bad;name", &id("vnet-d"), "Connected"),
    ]);
    let spoke = |name: &str, peerings: Value| {
        let mut row = vnet(SPOKE_SUB, "rg-a", name, json!(0));
        row["prefixes"] = json!(["10.1.0.0/24"]);
        row["peerings"] = peerings;
        row
    };
    let rows = [
        hub,
        spoke("vnet-a", json!([peering("a_to_hub", &hub_id, "Connected")])),
        spoke("vnet-b", json!([])),
        spoke("vnet-c", json!([peering("c_to_hub", &hub_id, "Disconnected")])),
        spoke("vnet-d", json!(null)),
    ];
    let found = hub_candidates(&rows, &subscriptions());
    let hub = found.iter().find(|v| v.name == "vnet-hub").unwrap();
    let listed: Vec<_> =
        hub.peerings.iter().map(|p| (p.vnet.as_str(), p.hub_name.as_deref(), p.fdai_name.as_deref(), p.connected)).collect();
    assert_eq!(
        listed,
        [
            ("vnet-a", Some("hub_to_a"), Some("a_to_hub"), true),
            ("vnet-b", Some("hub_to_b"), None, false),
            ("vnet-c", None, Some("c_to_hub"), false),
        ]
    );
    let first = &hub.peerings[0];
    assert_eq!((first.vnet_id.as_str(), first.resource_group.as_str(), first.region.as_str()), (id("vnet-a").as_str(), "rg-a", "koreacentral"));
    assert_eq!((first.subscription_id.as_str(), first.cidr.as_str()), (SPOKE_SUB, "10.1.0.0/24"));
}

fn session() -> BootstrapSessionState {
    let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
    s.accounts = vec![json!({"id": SPOKE_SUB, "name": "Spoke subscription", "tenant_id": "t"})];
    s.subscriptions = subscriptions();
    s
}

fn offered(s: &mut BootstrapSessionState, rows: &[Value]) -> Vec<String> {
    let body = finish_search(s, Ok((rows.to_vec(), false)));
    body["hub_vnets"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn target_vnet_is_not_offered_as_its_own_hub() {
    let mut s = session();
    s.resource_group = Some(String::from("rg-spoke"));
    s.vnet_name = Some(String::from("vnet-spoke"));
    let rows = [
        vnet(SPOKE_SUB, "RG-Spoke", "vnet-spoke", json!(0)),
        vnet(SPOKE_SUB, "rg-other", "vnet-spoke", json!(0)),
        vnet(HUB_SUB, "rg-spoke", "vnet-spoke", json!(0)),
        vnet(SPOKE_SUB, "rg-spoke", "vnet-hub", json!(0)),
    ];
    assert_eq!(offered(&mut s, &rows), ["vnet-hub", "vnet-spoke", "vnet-spoke"]);
    assert!(s.found_hub_vnets.len() == 4, "the support log still masks the target VNet");

    // The default name counts too, and the Hub installation has its own default.
    s.vnet_name = None;
    let default_name = resolve_planned_resources_with_network(
        &BootstrapMatrixSelection {
            runtime_platform: s.runtime_platform.clone(),
            database_placement: s.database_placement.clone(),
            deployment_mode: s.deployment_mode.clone(),
            region: s.region.clone(),
        },
        Some(SPOKE_SUB), Some("rg-spoke"), None, None, "private-backends", &s.naming,
    )
    .into_iter()
    .find(|r| r.key == "vnet")
    .unwrap()
    .name;
    let rows = [vnet(SPOKE_SUB, "rg-spoke", &default_name, json!(0)), vnet(SPOKE_SUB, "rg-spoke", "vnet-fdai-hub-krc", json!(0))];
    assert_eq!(offered(&mut s, &rows), ["vnet-fdai-hub-krc"]);
    s.install_target = String::from("lifecycle-hub");
    assert_eq!(offered(&mut s, &rows), [default_name]);
}

#[test]
fn every_search_result_has_a_state() {
    let mut s = session();
    assert_eq!(finish_search(&mut s, Ok((vec![], false)))["state"], "empty");
    let ready = finish_search(&mut s, Ok((vec![vnet(HUB_SUB, "rg-hub", "vnet-hub", json!(1))], true)));
    assert_eq!((&ready["state"], &ready["truncated"]), (&json!("ready"), &json!(true)));
    let failed = finish_search(&mut s, Err("no_permission"));
    assert_eq!((&failed["state"], failed["hub_vnets"].as_array().unwrap().len()), (&json!("no_permission"), 0));
    assert_eq!(s.found_hub_vnets.len(), 1, "a failed search keeps the names to mask");

    for (stderr, state) in [
        ("ERROR: Please run 'az login' to setup account.", "not_signed_in"),
        ("ERROR: AADSTS700082: The refresh token has expired due to inactivity.", "not_signed_in"),
        ("ERROR: Forbidden({\"error\":{\"code\":\"AuthorizationFailed\"}})", "no_permission"),
        ("ERROR: Bad Request({\"error\":{\"details\":[{\"code\":\"NoValidSubscriptionsInQueryRequest\"}]}})", "no_permission"),
        ("ERROR: Too Many Requests", "failed"),
        ("", "failed"),
    ] {
        assert_eq!(failure_state(stderr), state, "{stderr}");
    }
}

#[test]
fn pages_are_joined_until_the_token_ends() {
    let mut rows = Vec::new();
    let first = json!({"data": [{"id": "a"}], "$skipToken": "next", "resultTruncated": "true"});
    assert_eq!(take_page(&first, &mut rows), Ok((Some(String::from("next")), false)));
    assert_eq!(take_page(&json!({"data": [{"id": "b"}], "resultTruncated": "false"}), &mut rows), Ok((None, false)));
    assert_eq!(rows.len(), 2);
    assert_eq!(take_page(&json!({"data": [], "resultTruncated": "true"}), &mut rows), Ok((None, true)));
    assert_eq!(take_page(&json!({"error": {}}), &mut rows), Err("failed"));
}

#[test]
fn support_log_masks_found_names() {
    let mut s = session();
    let hub = vnet_id(HUB_SUB, "rg-corp-net", "vnet-corp-core");
    let mut core = vnet(HUB_SUB, "rg-corp-net", "vnet-corp-core", json!(1));
    core["peerings"] = json!([peering("corp-core_to_corp-app", &vnet_id(SPOKE_SUB, "rg-corp-app", "vnet-corp-app"), "Connected")]);
    let app = vnet(SPOKE_SUB, "rg-corp-app", "vnet-corp-app", json!(0));
    finish_search(&mut s, Ok((vec![core, app, firewall(HUB_SUB, "afw-corp-edge", "10.9.0.4", &hub)], false)));
    s.push_log("info", "network", "vnet-corp-core in rg-corp-net uses afw-corp-edge (Hub subscription) over corp-core_to_corp-app");
    let hub_state = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
    let body = support_log::build_bootstrap_support_log(&s, &hub_state, "all").to_string();
    assert!(body.contains(" uses "), "{body}");
    for raw in ["vnet-corp-core", "rg-corp-net", "afw-corp-edge", "corp-core_to_corp-app", "Hub subscription", HUB_SUB] {
        assert!(!body.contains(raw), "{raw} must be masked");
    }
}

#[tokio::test]
async fn endpoint_checks_the_origin_and_reports_a_missing_sign_in() {
    let ctx = Arc::new(BootstrapContext {
        hub: LifecycleHubState::open_ephemeral("http://127.0.0.1:8022"),
        session: RwLock::new(new_bootstrap_session(BootstrapDefaults::from_env())),
        active_task_seq: std::sync::atomic::AtomicU64::new(0),
        active_task: std::sync::Mutex::new(None),
        checkpoint_path: None,
        checkpoint_io_lock: Arc::new(std::sync::Mutex::new(())),
        test_script_override: None,
    });
    let call = |origin: &'static str| {
        let ctx = Arc::clone(&ctx);
        async move {
            let mut headers = HeaderMap::new();
            headers.insert("host", HeaderValue::from_static("127.0.0.1:8021"));
            headers.insert("origin", HeaderValue::from_static(origin));
            let resp = handle_setup_api_hub_networks(State(ctx), headers).await;
            let status = resp.status();
            let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap())
        }
    };
    assert_eq!(call("https://attacker.example").await.0, StatusCode::FORBIDDEN);
    let (status, body) = call("http://127.0.0.1:8021").await;
    assert_eq!((status, &body["state"]), (StatusCode::OK, &json!("not_signed_in")));
    ctx.session.write().unwrap().accounts = session().accounts;
    assert_eq!(call("http://127.0.0.1:8021").await.1["state"], "failed");
}

#[test]
fn subnets_tell_what_decides_their_use() {
    let vnet = json!({"subnets": [
        {"name": "apps", "addressPrefix": "10.1.0.64/26", "routeTable": {"id": "/s/routeTables/corp-rt"}},
        {"name": "vms", "addressPrefixes": ["10.1.0.0/28"], "ipConfigurations": [{"id": "nic"}],
         "delegations": [{"serviceName": "Microsoft.Web/serverFarms"}]},
        {"addressPrefix": "10.1.0.128/28"},
    ]});
    assert_eq!(
        subnet_choices(&vnet),
        [
            json!({"name": "apps", "cidr": "10.1.0.64/26", "used": false, "service": "", "route_table": "corp-rt"}),
            json!({"name": "vms", "cidr": "10.1.0.0/28", "used": true, "service": "Microsoft.Web/serverFarms", "route_table": ""}),
        ]
    );
    assert!(subnet_choices(&json!({})).is_empty());
}
