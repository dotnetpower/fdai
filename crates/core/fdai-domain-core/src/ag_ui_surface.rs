// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-Dependency Declarative AG-UI Surface Compiler & Pure-Rust Graph/Chart Layout Engine.
//!
//! Produces typed, schema-validated inline visual surfaces (graphs, CIDR overlap maps,
//! Conformal 90% digital-twin interval plots, unmeasured-safe bar charts, bitemporal timelines,
//! Pantheon deliberation matrices, and 7-safeguard HIL steppers) strictly from grounded server data.
//!
//! Constitutional invariants:
//! - Zero external dependencies (`std` + workspace `serde_json` only).
//! - Zero raw HTML/JS over the wire (declarative coordinates & typed payloads only).
//! - Unmeasured metrics NEVER substituted with `0`.
//! - Always `execution_authority = false`; all UI actions restricted to read-only whitelist.

use crate::constitutional_command_deck::{
    CausalTwinAnalysisReceipt, NornsDistilledRegoRule, PantheonDeliberationMatrix,
    SevenSafeguardActionProposal,
};
use crate::network_posture_analyzer::CidrOverlapFinding;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const ALLOWED_AG_UI_ACTIONS: &[&str] = &[
    "expand_hop",
    "compare_twin_branch",
    "inspect_summary",
    "distill_norns_shadow",
    "ask_followup",
];

pub const MAX_GRAPH_NODES: usize = 16;
pub const MAX_GRAPH_EDGES: usize = 28;
/// Calls that the drawing under an answer shows.
pub const MAX_CALLS: usize = 24;
const MAX_REQUEST_STEPS: usize = 40;
pub const MAX_BAR_ITEMS: usize = 16;
pub const MAX_CIDR_TRACKS: usize = 16;
pub const MAX_TIMELINE_EVENTS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdgeInput {
    pub root_id: String,
    pub from_id: String,
    pub to_id: String,
    pub link_type: String,
    pub direction: String,
    pub hop_depth: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricBarItem {
    pub id: String,
    pub label: String,
    pub value: Option<f64>,
    pub measured: bool,
    pub unit: String,
    pub tone: String, // "neutral" | "ok" | "warn" | "bad"
    pub detail: String,
}

/// Recorded changes in one hour or one day of the timeline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeBucket {
    pub label: String,
    pub created: i64,
    pub updated: i64,
    pub deleted: i64,
}

/// One created or deleted resource that the timeline names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeEvent {
    pub name: String,
    pub resource_type: String,
    pub resource_group: String,
    /// `create` or `delete`.
    pub kind: String,
    pub at: String,
    pub still_present: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgUiSurface {
    pub surface_id: String,
    pub kind: &'static str,
    pub title_ko: String,
    pub title_en: String,
    pub subtitle_ko: String,
    pub subtitle_en: String,
    pub epistemic_rank: u8,
    pub as_of_kst: String,
    pub execution_authority: bool,
    pub actions: Vec<Value>,
    pub payload: Value,
}

impl AgUiSurface {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "schema_version": "fdai-ag-ui-v1",
            "surface_id": self.surface_id,
            "kind": self.kind,
            "title_ko": self.title_ko,
            "title_en": self.title_en,
            "subtitle_ko": self.subtitle_ko,
            "subtitle_en": self.subtitle_en,
            "epistemic_rank": self.epistemic_rank,
            "as_of_kst": self.as_of_kst,
            "execution_authority": false,
            "actions": self.actions,
            "payload": self.payload,
        })
    }
}

/// Validate a renderer-to-agent AG-UI action name against the strict read-only whitelist.
pub fn validate_ag_ui_action(action_id: &str) -> Result<&'static str, &'static str> {
    let clean = action_id.trim();
    for allowed in ALLOWED_AG_UI_ACTIONS {
        if clean.eq_ignore_ascii_case(allowed) {
            return Ok(allowed);
        }
    }
    Err("ag_ui_readonly_action_violation")
}

fn sanitize_text(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 100.0).round() / 100.0
}

fn short_node_label(id: &str) -> String {
    let clean = sanitize_text(id, 240);
    let mut parts = clean.rsplit('/');
    let tail = parts.next().unwrap_or(&clean);
    if tail.is_empty() {
        return clean.chars().take(36).collect();
    }
    if tail.eq_ignore_ascii_case("default") {
        if let Some(prev) = parts.next() {
            if !prev.is_empty() {
                return format!("{prev}/{tail}").chars().take(36).collect();
            }
        }
    }
    tail.chars().take(36).collect()
}

fn classify_node_kind(id: &str) -> &'static str {
    let low = id.to_ascii_lowercase();
    // 0. Resource Group IDs (e.g. `scope-.../resource-group/rg-fdaiaks-dev-wus2` or `/resourcegroups/rg-...`)
    // MUST be checked first so RG names containing `aks`, `vm`, or `psql` are never misclassified as workloads.
    if ((low.contains("/resource-group/")
        || low.contains("/resourcegroups/")
        || low.contains("resource-group"))
        && !low.contains("/providers/"))
        || low.starts_with("rg/")
    {
        return "rg";
    }
    // 1. Prioritize explicit ARM child/resource-type segments before generic resource-name substrings
    // so `/privatednszonegroups/default`, `/disks/avatar-worker-01-os`, or `/runcommands/...` classify accurately.
    if low.contains("/privatednszonegroups/") {
        "dns"
    } else if low.contains("/runcommands/") {
        "run_command"
    } else if low.contains("/disks/") || low.contains("manageddisks") {
        "disk"
    } else if low.contains("/privateendpoints/") || low.contains("privateendpoints") {
        "pe"
    } else if low.contains("/networkinterfaces/") || low.contains("networkinterfaces") {
        "nic"
    } else if low.contains("virtualnetworks") && low.contains("/subnets/") {
        "subnet"
    } else if low.contains("/dbforpostgresql/") || low.contains("postgresql") || low.contains("postgres") || low.contains("/psql-") {
        "postgres"
    } else if low.contains("/dbformysql/") || low.contains("/microsoft.sql/") || low.contains("/documentdb/") || low.contains("/microsoft.cache/") || low.contains("/databases/") {
        "database"
    } else if low.contains("/virtualnetworks/") || low.contains("virtualnetworks") || low.contains("vnet") {
        "vnet"
    } else if low.contains("/subnets/") || low.contains("subnet") {
        "subnet"
    } else if low.contains("networksecuritygroups") || low.contains("nsg") {
        "nsg"
    } else if low.contains("-pe") || low.contains("/pe-") {
        "pe"
    } else if low.contains("azurefirewalls") || low.contains("afw") || low.contains("firewall") {
        "firewall"
    } else if low.contains("applicationgateways") || low.contains("appgw") {
        "appgw"
    } else if low.contains("loadbalancers") || low.contains("load-balancer") {
        "lb"
    } else if low.contains("publicipaddresses") || low.contains("public-ip") {
        "pip"
    } else if low.contains("/nic") {
        "nic"
    } else if low.contains("routetables") || low.contains("route-table") {
        "route_table"
    } else if low.contains("bastion") {
        "bastion"
    } else if low.contains("natgateways") || low.contains("nat-gateway") {
        "nat"
    } else if low.contains("/pod/") {
        "pod"
    } else if low.contains("/workload/")
        || low.contains("/ns/")
        || low.contains("managedclusters")
        || low.contains("aks")
    {
        "aks"
    } else if low.contains("virtualmachinescalesets") || low.contains("vmss") {
        "vmss"
    } else if low.contains("/virtualmachines/") || low.contains("/vm-") || low.contains("worker-") {
        "vm"
    } else if low.contains("keyvault") || low.contains("/vaults/") {
        "keyvault"
    } else if low.contains("storageaccounts") || low.contains("storage") {
        "storage"
    } else if low.contains("containerapps") {
        "container_app"
    } else if low.contains("containerregistry") || low.contains("/registries/") {
        "acr"
    } else if low.contains("managedidentity") || low.contains("userassignedidentities") {
        "identity"
    } else if low.contains("dnszones") || low.contains("privatednszones") {
        "dns"
    } else if low.contains("apimanagement") || low.contains("apim") {
        "apim"
    } else if low.contains("openai") || low.contains("cognitiveservices") {
        "openai"
    } else if low.contains("resource-group") && !low.contains("/providers/") || low.starts_with("rg/") {
        "rg"
    } else if low.contains("observer/") || low.contains("monitor") || low.contains("insights") {
        "monitor"
    } else if low.contains("state/") || low.contains("rule") || low.contains("policy") {
        "policy"
    } else {
        "resource"
    }
}

/// Map canonical node kind to a verified local official Azure SVG icon (`/azure-icons/*.svg`).
#[must_use]
pub fn icon_path_for_node_kind(kind: &str) -> &'static str {
    match kind {
        "vnet" => "/azure-icons/virtual-network.svg",
        "subnet" => "/azure-icons/subnet.svg",
        "nsg" => "/azure-icons/network-security-group.svg",
        "pe" => "/azure-icons/private-endpoint.svg",
        "firewall" => "/azure-icons/firewall.svg",
        "appgw" => "/azure-icons/application-gateway.svg",
        "lb" => "/azure-icons/load-balancer.svg",
        "pip" => "/azure-icons/public-ip.svg",
        "nic" => "/azure-icons/network-interface.svg",
        "route_table" => "/azure-icons/route-table.svg",
        "bastion" => "/azure-icons/bastion.svg",
        "nat" => "/azure-icons/nat.svg",
        "aks" | "pod" => "/azure-icons/kubernetes-services.svg",
        "vm" => "/azure-icons/virtual-machine.svg",
        "vmss" => "/azure-icons/vm-scale-sets.svg",
        "disk" => "/azure-icons/disks.svg",
        "run_command" => "/azure-icons/virtual-machine.svg",
        "keyvault" => "/azure-icons/key-vault.svg",
        "postgres" | "database" => "/azure-icons/postgresql.svg",
        "storage" => "/azure-icons/storage-account.svg",
        "container_app" => "/azure-icons/container-apps.svg",
        "acr" => "/azure-icons/container-registry.svg",
        "identity" => "/azure-icons/managed-identity.svg",
        "dns" => "/azure-icons/dns-zones.svg",
        "apim" => "/azure-icons/api-management-services.svg",
        "openai" => "/azure-icons/azure-openai.svg",
        "rg" => "/azure-icons/resource-groups.svg",
        "monitor" => "/azure-icons/monitor.svg",
        "policy" => "/azure-icons/policy.svg",
        _ => "/azure-icons/resource-graph.svg",
    }
}

fn node_kind_labels(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "vnet" => ("가상 네트워크", "VNet"),
        "subnet" => ("서브넷", "Subnet"),
        "nsg" => ("보안 그룹", "NSG"),
        "pe" => ("프라이빗 EP", "Private EP"),
        "firewall" => ("방화벽", "Firewall"),
        "appgw" => ("앱 게이트웨이", "AppGW"),
        "lb" => ("로드밸런서", "Load Balancer"),
        "pip" => ("공용 IP", "Public IP"),
        "nic" => ("네트워크 NIC", "NIC"),
        "route_table" => ("라우트 테이블", "Route Table"),
        "aks" => ("AKS 클러스터", "AKS"),
        "pod" => ("K8s Pod", "Pod"),
        "vm" => ("가상머신", "VM"),
        "vmss" => ("VMSS", "VMSS"),
        "disk" => ("디스크", "Disk"),
        "run_command" => ("실행 명령", "Run Command"),
        "keyvault" => ("키 볼트", "Key Vault"),
        "postgres" => ("PostgreSQL", "PostgreSQL"),
        "database" => ("데이터베이스", "Database"),
        "storage" => ("스토리지", "Storage"),
        "container_app" => ("컨테이너 앱", "Container App"),
        "acr" => ("컨테이너 레지스트리", "ACR"),
        "identity" => ("관리 ID", "Managed Identity"),
        "dns" => ("DNS 영역", "DNS Zone"),
        "rg" => ("리소스 그룹", "Resource Group"),
        "monitor" => ("관측/모니터", "Observer"),
        "policy" => ("상태/정책", "State/Policy"),
        _ => ("리소스", "Resource"),
    }
}

fn edge_link_labels(link_type: &str) -> (&'static str, &'static str) {
    match link_type.trim().to_ascii_lowercase().as_str() {
        "contains" => ("포함", "contains"),
        "attached_to" => ("연결", "attached"),
        "private_endpoint_to" => ("PE 연결", "private EP"),
        "routes_to" => ("라우팅", "routes to"),
        "peered_with" => ("피어링", "peered"),
        "uses_subnet" => ("서브넷", "subnet"),
        "protected_by" => ("보안 적용", "protected by"),
        "depends_on" => ("의존", "depends on"),
        "member_of" => ("소속", "member of"),
        "hosted_on" => ("호스팅", "hosted on"),
        "accesses" => ("접근", "accesses"),
        _ => ("연결", "linked"),
    }
}

fn u32_to_ipv4(ip: u32) -> String {
    format!(
        "{}.{}.{}.{}",
        (ip >> 24) & 0xff,
        (ip >> 16) & 0xff,
        (ip >> 8) & 0xff,
        ip & 0xff
    )
}

fn format_with_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().enumerate() {
        if idx > 0 && (s.len() - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Deterministic Nice-Number axis ceiling (`1, 2, 5 * 10^n`) without external libraries.
#[must_use]
pub fn nice_axis_max(raw_max: f64) -> f64 {
    if !raw_max.is_finite() || raw_max <= 0.0 {
        return 1.0;
    }
    let exp = raw_max.log10().floor();
    let mag = 10_f64.powf(exp);
    let frac = raw_max / mag;
    let nice_frac = if frac <= 1.0 {
        1.0
    } else if frac <= 2.0 {
        2.0
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    round2(nice_frac * mag)
}

fn parse_ipv4_cidr_bounds(cidr: &str) -> Option<(u32, u32)> {
    let (ip_str, prefix_str) = cidr.trim().split_once('/')?;
    let prefix: u32 = prefix_str.parse().ok()?;
    if prefix > 32 {
        return None;
    }
    let octets: Vec<u32> = ip_str
        .split('.')
        .map(|p| p.parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()?;
    if octets.len() != 4 || octets.iter().any(|&o| o > 255) {
        return None;
    }
    let ip = (octets[0] << 24) | (octets[1] << 16) | (octets[2] << 8) | octets[3];
    let mask = if prefix == 0 {
        0_u32
    } else {
        u32::MAX << (32 - prefix)
    };
    let start = ip & mask;
    let end = start | (!mask);
    Some((start, end))
}

/// Relations of one kind that leave or enter the same resource share one label next to it. A label
/// on each of them would cover the others.
fn share_edge_labels(
    edges: &mut [Value],
    positions: &BTreeMap<String, (f64, f64, usize)>,
    node_w: f64,
    node_h: f64,
) {
    const SHARED_FROM: usize = 3;
    const LABEL_GAP: f64 = 32.0;
    // One end of a relation, the side it leaves on, and the kind of the relation.
    type Fan = (&'static str, String, bool, String);
    let x_of = |id: &str| positions.get(id).map_or(0.0, |p| p.0);
    let fan = |e: &Value, end: &'static str| -> Fan {
        let (from, to) = (e["from"].as_str().unwrap_or(""), e["to"].as_str().unwrap_or(""));
        let (hub, far) = if end == "from" { (from, to) } else { (to, from) };
        (end, hub.to_string(), x_of(far) >= x_of(hub), e["label_en"].to_string())
    };
    let mut sizes: BTreeMap<Fan, usize> = BTreeMap::new();
    for e in edges.iter() {
        for end in ["from", "to"] {
            *sizes.entry(fan(e, end)).or_default() += 1;
        }
    }
    let beside = |hub: &str, right: bool, row: usize| {
        let (x, y, _) = positions.get(hub).copied().unwrap_or_default();
        let x = if right { x + node_w + LABEL_GAP } else { x - LABEL_GAP };
        (round2(x), round2(y + node_h / 2.0 + row as f64 * 20.0))
    };
    let mut labelled: BTreeSet<Fan> = BTreeSet::new();
    let mut rows: BTreeMap<(String, bool), usize> = BTreeMap::new();
    let mut placed: Vec<(f64, f64)> = Vec::new();
    let mut single: Vec<usize> = Vec::new();
    for (i, e) in edges.iter_mut().enumerate() {
        let (from, to) = (fan(e, "from"), fan(e, "to"));
        let group = if sizes[&from] >= sizes[&to] { from } else { to };
        if sizes[&group] < SHARED_FROM {
            single.push(i);
            continue;
        }
        if !labelled.insert(group.clone()) {
            e["label_shared"] = json!(true);
            continue;
        }
        let row = rows.entry((group.1.clone(), group.2)).or_default();
        let at = beside(&group.1, group.2, *row);
        *row += 1;
        (e["mid_x"], e["mid_y"]) = (json!(at.0), json!(at.1));
        placed.push(at);
    }
    // A label of a single relation moves next to the source when it would cover another label.
    for i in single {
        let e = &mut edges[i];
        let at = (e["mid_x"].as_f64().unwrap_or(0.0), e["mid_y"].as_f64().unwrap_or(0.0));
        let covers = |at: (f64, f64)| placed.iter().any(|p| (p.0 - at.0).abs() < 52.0 && (p.1 - at.1).abs() < 19.0);
        let at = if covers(at) {
            let (_, hub, right, _) = fan(e, "from");
            beside(&hub, right, 0)
        } else {
            at
        };
        (e["mid_x"], e["mid_y"]) = (json!(at.0), json!(at.1));
        placed.push(at);
    }
}

pub fn build_topology_graph_surface(
    surface_id: &str,
    edges: &[GraphEdgeInput],
    as_of_kst: &str,
) -> Option<AgUiSurface> {
    if edges.is_empty() {
        return None;
    }

    // Sort edges by hop_depth ASC first so Hop 1 direct connections are NEVER dropped by MAX_GRAPH_NODES.
    let mut sorted_edges: Vec<&GraphEdgeInput> = edges.iter().collect();
    sorted_edges.sort_by_key(|e| (e.hop_depth.clamp(1, 3), e.from_id.as_str(), e.to_id.as_str()));

    // 3-Zone directional layering:
    //   slot 0 = Parent Scope (inbound `contains`, e.g. Resource Group containing the seed)
    //   slot 1 = Target / Seed (Hop 0)
    //   slot 2 = Direct Connected (Hop 1)
    //   slot 3 = 2-Hop Impact
    //   slot 4 = 3-Hop Scope
    let mut seed_set: BTreeSet<String> = BTreeSet::new();
    for e in &sorted_edges {
        let root_c = sanitize_text(&e.root_id, 240);
        if !root_c.is_empty() {
            seed_set.insert(root_c);
        }
    }
    let mut parent_rg_set: BTreeSet<String> = BTreeSet::new();
    for e in &sorted_edges {
        let root_c = sanitize_text(&e.root_id, 240);
        let from_c = sanitize_text(&e.from_id, 240);
        let to_c = sanitize_text(&e.to_id, 240);
        let ltype = e.link_type.trim().to_ascii_lowercase();
        if ltype == "contains"
            && (to_c == root_c || seed_set.contains(&to_c) || classify_node_kind(&from_c) == "rg")
            && !seed_set.contains(&from_c)
        {
            parent_rg_set.insert(from_c);
        }
    }

    let mut node_layer: BTreeMap<String, usize> = BTreeMap::new();
    let mut bounded_edges: Vec<GraphEdgeInput> = Vec::new();
    let mut seen_edge_keys: BTreeSet<(String, String, String)> = BTreeSet::new();

    for e in sorted_edges {
        if bounded_edges.len() >= MAX_GRAPH_EDGES {
            break;
        }
        let from_c = sanitize_text(&e.from_id, 240);
        let to_c = sanitize_text(&e.to_id, 240);
        let root_c = sanitize_text(&e.root_id, 240);
        let ltype = sanitize_text(&e.link_type, 48);
        if from_c.is_empty() || to_c.is_empty() || from_c == to_c {
            continue;
        }
        // Suppress redundant transitive RG --contains--> child-of-seed shortcut edges when RG already contains seed.
        if ltype.eq_ignore_ascii_case("contains")
            && parent_rg_set.contains(&from_c)
            && !seed_set.contains(&to_c)
            && e.hop_depth >= 2
        {
            continue;
        }
        if !seen_edge_keys.insert((from_c.clone(), to_c.clone(), ltype.clone())) {
            continue;
        }
        let depth = e.hop_depth.clamp(1, 3);
        let from_is_seed = seed_set.contains(&from_c) || from_c == root_c;
        let to_is_seed = seed_set.contains(&to_c) || to_c == root_c;
        let from_is_parent = parent_rg_set.contains(&from_c) && !from_is_seed;
        let to_is_parent = parent_rg_set.contains(&to_c) && !to_is_seed;
        let (from_slot, to_slot) = if from_is_parent && to_is_seed {
            (0, 1)
        } else if from_is_seed && to_is_parent {
            (1, 0)
        } else if from_is_seed {
            (1, (1 + depth).min(4))
        } else if to_is_seed {
            ((1 + depth).min(4), 1)
        } else if from_is_parent {
            (0, (1 + depth).min(4))
        } else if to_is_parent {
            ((1 + depth).min(4), 0)
        } else if e.direction.eq_ignore_ascii_case("inbound") {
            ((1 + depth).min(4), depth.clamp(1, 4))
        } else {
            (depth.clamp(1, 4), (1 + depth).min(4))
        };

        let cur_nodes = node_layer.len();
        let new_needed = usize::from(!node_layer.contains_key(&from_c))
            + usize::from(!node_layer.contains_key(&to_c));
        if cur_nodes + new_needed > MAX_GRAPH_NODES {
            continue;
        }
        let assign_slot = |map: &mut BTreeMap<String, usize>, id: &str, slot: usize| {
            map.entry(id.to_string())
                .and_modify(|cur| {
                    if slot == 1 || (slot == 0 && *cur != 1) || (*cur > 1 && slot < *cur) {
                        *cur = slot;
                    }
                })
                .or_insert(slot);
        };
        assign_slot(&mut node_layer, &from_c, from_slot);
        assign_slot(&mut node_layer, &to_c, to_slot);

        bounded_edges.push(GraphEdgeInput {
            root_id: root_c,
            from_id: from_c,
            to_id: to_c,
            link_type: ltype,
            direction: if e.direction.eq_ignore_ascii_case("inbound") {
                String::from("inbound")
            } else {
                String::from("outbound")
            },
            hop_depth: depth,
        });
    }

    if node_layer.is_empty() || bounded_edges.is_empty() {
        return None;
    }

    // Group nodes into directional 5-slot columns (0=Parent, 1=Seed, 2=Direct, 3=2-Hop, 4=3-Hop).
    let mut columns: [Vec<String>; 5] = Default::default();
    for (nid, layer) in &node_layer {
        columns[(*layer).min(4)].push(nid.clone());
    }

    // 2-pass Barycenter ordering to minimize edge crossings between adjacent layers.
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for e in &bounded_edges {
        adj.entry(e.from_id.clone()).or_default().push(e.to_id.clone());
        adj.entry(e.to_id.clone()).or_default().push(e.from_id.clone());
    }
    for _pass in 0..2 {
        let mut rank_map: BTreeMap<String, f64> = BTreeMap::new();
        for col in &columns {
            for (idx, nid) in col.iter().enumerate() {
                rank_map.insert(nid.clone(), idx as f64);
            }
        }
        for col in &mut columns {
            col.sort_by(|a, b| {
                let bary = |id: &str| -> f64 {
                    let Some(nbrs) = adj.get(id) else {
                        return 0.0;
                    };
                    let mut sum = 0.0;
                    let mut cnt = 0.0;
                    for nb in nbrs {
                        if let Some(&r) = rank_map.get(nb) {
                            sum += r;
                            cnt += 1.0;
                        }
                    }
                    if cnt > 0.0 {
                        sum / cnt
                    } else {
                        rank_map.get(id).copied().unwrap_or(0.0)
                    }
                };
                bary(a).total_cmp(&bary(b)).then_with(|| a.cmp(b))
            });
        }
    }

    // Compact non-empty layers sequentially with wider cards and top column headers.
    let active_cols: Vec<(usize, Vec<String>)> = columns
        .into_iter()
        .enumerate()
        .filter(|(_, c)| !c.is_empty())
        .collect();

    const NODE_W: f64 = 220.0;
    const COL_GAP: f64 = 284.0;
    const PAD_X: f64 = 24.0;
    const HEADER_H: f64 = 42.0;
    const PAD_Y: f64 = 22.0;

    let max_rows = active_cols.iter().map(|(_, c)| c.len()).max().unwrap_or(1);
    // A long column is packed closer, so that the graph stays readable without scrolling.
    let (node_h, row_gap) = if max_rows > 8 { (46.0, 53.0) } else { (52.0, 70.0) };
    let vb_w = round2(PAD_X * 2.0 + (active_cols.len().saturating_sub(1) as f64) * COL_GAP + NODE_W);
    let vb_h = round2(
        (HEADER_H + PAD_Y * 2.0 + (max_rows.saturating_sub(1) as f64) * row_gap + node_h)
            .max(210.0),
    );

    let mut pos_map: BTreeMap<String, (f64, f64, usize)> = BTreeMap::new();
    let mut node_values: Vec<Value> = Vec::new();
    let mut col_headers: Vec<Value> = Vec::new();
    for (col_idx, (slot_layer, col_nodes)) in active_cols.iter().enumerate() {
        let col_height = (col_nodes.len().saturating_sub(1) as f64) * row_gap + node_h;
        let top_offset =
            HEADER_H + PAD_Y + ((vb_h - HEADER_H - PAD_Y * 2.0 - col_height).max(0.0) / 2.0);
        let x = round2(PAD_X + (col_idx as f64) * COL_GAP);
        let (hdr_ko, hdr_en, zone_slug, zone_ko, zone_en, display_hop) = match slot_layer {
            0 => ("상위 소속", "Parent", "parent", "상위 소속", "Parent", 1_usize),
            1 => ("질문한 리소스", "Asked resource", "seed", "질문한 리소스", "Target", 0_usize),
            2 => ("직접 연결", "Direct", "direct", "직접 연결", "Direct", 1_usize),
            3 => ("간접 연결 (2단계)", "Indirect (2 steps)", "impact", "간접 연결", "Indirect", 2_usize),
            _ => ("간접 연결 (3단계)", "Indirect (3 steps)", "scope", "간접 연결", "Indirect", 3_usize),
        };
        col_headers.push(json!({
            "hop": display_hop,
            "zone": zone_slug,
            "x": x,
            "w": NODE_W,
            "label_ko": hdr_ko,
            "label_en": hdr_en,
            "count": col_nodes.len(),
        }));
        for (row_idx, nid) in col_nodes.iter().enumerate() {
            let y = round2(top_offset + (row_idx as f64) * row_gap);
            let kind = classify_node_kind(nid);
            let (kind_ko, kind_en) = node_kind_labels(kind);
            pos_map.insert(nid.clone(), (x, y, *slot_layer));
            node_values.push(json!({
                "id": nid,
                "label": short_node_label(nid),
                "kind": kind,
                "kind_label_ko": kind_ko,
                "kind_label_en": kind_en,
                "icon": icon_path_for_node_kind(kind),
                "hop": display_hop,
                "zone": zone_slug,
                "zone_label_ko": zone_ko,
                "zone_label_en": zone_en,
                "x": x,
                "y": y,
                "w": NODE_W,
                "h": node_h,
                "is_seed": *slot_layer == 1,
            }));
        }
    }

    let mut edge_values: Vec<Value> = Vec::new();
    let mut pair_counts: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let t_spread: [f64; 5] = [0.50, 0.36, 0.64, 0.42, 0.58];
    for e in &bounded_edges {
        let (Some(&(fx, fy, f_slot)), Some(&(tx, ty, t_slot))) =
            (pos_map.get(&e.from_id), pos_map.get(&e.to_id))
        else {
            continue;
        };
        if f_slot == t_slot && bounded_edges.len() > 1 {
            let has_cross_col = bounded_edges.iter().any(|oe| {
                matches!(
                    (pos_map.get(&oe.from_id), pos_map.get(&oe.to_id)),
                    (Some(&(_, _, a)), Some(&(_, _, b))) if a != b
                )
            });
            if has_cross_col {
                continue;
            }
        }
        let (x1, y1, x2, y2) = if fx < tx {
            (fx + NODE_W, fy + node_h / 2.0, tx, ty + node_h / 2.0)
        } else if fx > tx {
            (fx, fy + node_h / 2.0, tx + NODE_W, ty + node_h / 2.0)
        } else {
            (fx + NODE_W, fy + node_h / 2.0, tx + NODE_W, ty + node_h / 2.0)
        };
        let path_d = if (fx - tx).abs() < 1.0 {
            let cx = round2(x1 + 36.0);
            format!(
                "M {} {} C {} {}, {} {}, {} {}",
                round2(x1),
                round2(y1),
                cx,
                round2(y1),
                cx,
                round2(y2),
                round2(x2),
                round2(y2)
            )
        } else {
            let mid_x = round2((x1 + x2) / 2.0);
            format!(
                "M {} {} C {} {}, {} {}, {} {}",
                round2(x1),
                round2(y1),
                mid_x,
                round2(y1),
                mid_x,
                round2(y2),
                round2(x2),
                round2(y2)
            )
        };
        let pair_key = (f_slot.min(t_slot), f_slot.max(t_slot));
        let idx_in_pair = *pair_counts.entry(pair_key).and_modify(|c| *c += 1).or_insert(0);
        let t = t_spread[idx_in_pair % t_spread.len()];
        let (lbl_ko, lbl_en) = edge_link_labels(&e.link_type);
        let (lbl_x, lbl_y) = if (fx - tx).abs() < 1.0 {
            (round2(x1 + 36.0), round2((y1 + y2) / 2.0))
        } else {
            let omt = 1.0 - t;
            let mid_x = (x1 + x2) / 2.0;
            let bx = omt.powi(3) * x1 + 3.0 * omt.powi(2) * t * mid_x + 3.0 * omt * t.powi(2) * mid_x + t.powi(3) * x2;
            let by = omt.powi(3) * y1 + 3.0 * omt.powi(2) * t * y1 + 3.0 * omt * t.powi(2) * y2 + t.powi(3) * y2;
            (round2(bx), round2(by))
        };
        edge_values.push(json!({
            "from": e.from_id,
            "to": e.to_id,
            "link_type": e.link_type,
            "label_ko": lbl_ko,
            "label_en": lbl_en,
            "direction": e.direction,
            "hop_depth": e.hop_depth,
            "path_d": path_d,
            "mid_x": lbl_x,
            "mid_y": lbl_y,
        }));
    }

    share_edge_labels(&mut edge_values, &pos_map, NODE_W, node_h);

    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "topology_graph",
        title_ko: format!(
            "리소스 관계도 (리소스 {}개 · 관계 {}건)",
            node_values.len(),
            edge_values.len()
        ),
        title_en: format!(
            "Resource relationships ({} resources · {} relations)",
            node_values.len(),
            edge_values.len()
        ),
        subtitle_ko: String::from(
            "인벤토리에 기록된 관계 기준",
        ),
        subtitle_en: String::from(
            "From the relations recorded in the inventory",
        ),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: vec![
            json!({"id": "expand_hop", "label_ko": "이 리소스를 중심으로 보기", "label_en": "Center on this resource"}),
            json!({"id": "ask_followup", "label_ko": "이 리소스 질문", "label_en": "Ask about this resource"}),
        ],
        payload: json!({
            "view_box": { "width": vb_w, "height": vb_h },
            "layer_count": active_cols.len(),
            "columns": col_headers,
            "nodes": node_values,
            "edges": edge_values,
        }),
    })
}

/// Surface 2: Pure-Rust IPv4 `u32` CIDR Overlap 2-Track Diagram (separate Track A / Track B + collision band).
#[must_use]
pub fn build_cidr_overlap_map_surface(
    surface_id: &str,
    overlaps: &[CidrOverlapFinding],
    as_of_kst: &str,
) -> Option<AgUiSurface> {
    if overlaps.is_empty() {
        return None;
    }
    let mut tracks: Vec<Value> = Vec::new();
    let mut identical_count = 0_usize;
    let mut containment_count = 0_usize;
    let mut partial_count = 0_usize;

    for ov in overlaps.iter().take(MAX_CIDR_TRACKS) {
        let Some((a_start, a_end)) = parse_ipv4_cidr_bounds(&ov.cidr_a) else {
            continue;
        };
        let Some((b_start, b_end)) = parse_ipv4_cidr_bounds(&ov.cidr_b) else {
            continue;
        };
        let span_min = a_start.min(b_start) as f64;
        let span_max = a_end.max(b_end) as f64;
        let span_len = (span_max - span_min + 1.0).max(1.0);
        let ov_start_u = a_start.max(b_start);
        let ov_end_u = a_end.min(b_end);

        let norm = |s: f64, e: f64| -> (f64, f64) {
            let left = ((s - span_min) / span_len * 100.0).clamp(0.0, 96.0);
            let width = (((e - s + 1.0) / span_len) * 100.0).clamp(6.0, 100.0 - left);
            (round2(left), round2(width))
        };
        let (a_left, a_w) = norm(a_start as f64, a_end as f64);
        let (b_left, b_w) = norm(b_start as f64, b_end as f64);
        let (ov_left, ov_w, ov_ips, ov_range) = if ov_end_u >= ov_start_u {
            let (ol, ow) = norm(ov_start_u as f64, ov_end_u as f64);
            let cnt = (u64::from(ov_end_u) - u64::from(ov_start_u)) + 1;
            (
                ol,
                ow,
                cnt,
                format!("{} - {}", u32_to_ipv4(ov_start_u), u32_to_ipv4(ov_end_u)),
            )
        } else {
            (0.0, 0.0, 0, String::new())
        };

        let a_ips = (u64::from(a_end) - u64::from(a_start)) + 1;
        let b_ips = (u64::from(b_end) - u64::from(b_start)) + 1;
        let rel_clean = sanitize_text(ov.relation, 24);
        let (rel_ko, rel_en) = match rel_clean.as_str() {
            "identical" => {
                identical_count += 1;
                ("완전 동일 대역", "Identical CIDR")
            }
            "contains" => {
                containment_count += 1;
                ("A가 B 포함", "A contains B")
            }
            "contained_by" => {
                containment_count += 1;
                ("B가 A 포함", "B contains A")
            }
            _ => {
                partial_count += 1;
                ("부분 대역 충돌", "Partial Overlap")
            }
        };

        tracks.push(json!({
            "vnet_a": sanitize_text(&ov.label_a(), 160),
            "cidr_a": sanitize_text(&ov.cidr_a, 32),
            "a_range": format!("{} - {}", u32_to_ipv4(a_start), u32_to_ipv4(a_end)),
            "a_ip_count": a_ips,
            "a_ip_count_fmt": format_with_commas(a_ips),
            "vnet_b": sanitize_text(&ov.label_b(), 160),
            "cidr_b": sanitize_text(&ov.cidr_b, 32),
            "b_range": format!("{} - {}", u32_to_ipv4(b_start), u32_to_ipv4(b_end)),
            "b_ip_count": b_ips,
            "b_ip_count_fmt": format_with_commas(b_ips),
            "relation": rel_clean,
            "relation_ko": rel_ko,
            "relation_en": rel_en,
            "overlap_range": ov_range,
            "overlap_ip_count": ov_ips,
            "overlap_ip_count_fmt": format_with_commas(ov_ips),
            "a_left_pct": a_left,
            "a_width_pct": a_w,
            "b_left_pct": b_left,
            "b_width_pct": b_w,
            "overlap_left_pct": ov_left,
            "overlap_width_pct": ov_w,
        }));
    }
    if tracks.is_empty() {
        return None;
    }

    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "cidr_overlap_map",
        title_ko: format!("VNet IPv4 CIDR 주소공간 겹침 맵 ({}쌍)", overlaps.len()),
        title_en: format!("VNet IPv4 CIDR Overlap Map ({} pairs)", overlaps.len()),
        subtitle_ko: format!(
            "동일 대역 {identical_count}쌍 · 포함 관계 {containment_count}쌍 · 부분 충돌 {partial_count}쌍 (피어링 시 라우팅 충돌 주의)"
        ),
        subtitle_en: format!(
            "Identical {identical_count} · containment {containment_count} · partial {partial_count} (peering routing conflict)"
        ),
        epistemic_rank: 5,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: vec![
            json!({"id": "ask_followup", "label_ko": "충돌 VNet 해소 계획 질문", "label_en": "Ask remediation plan"}),
        ],
        payload: json!({
            "total_overlaps": overlaps.len(),
            "shown_count": tracks.len(),
            "identical_count": identical_count,
            "containment_count": containment_count,
            "partial_count": partial_count,
            "tracks": tracks,
        }),
    })
}

/// Surface 3: Copy-on-Write Digital Twin Conformal 90% Interval (Forest Plot) Spec.
#[must_use]
pub fn build_twin_conformal_chart_surface(
    surface_id: &str,
    causal: &CausalTwinAnalysisReceipt,
    as_of_kst: &str,
) -> Option<AgUiSurface> {
    if causal.twin_simulation.branches.is_empty() {
        return None;
    }
    let rec_id = causal.twin_simulation.recommended_branch_id.as_deref();
    let branches: Vec<Value> = causal
        .twin_simulation
        .branches
        .iter()
        .map(|b| {
            let lower = if b.conformal_lower.is_finite() {
                b.conformal_lower.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let point = if b.predicted_outcome.is_finite() {
                b.predicted_outcome.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let upper = if b.conformal_upper.is_finite() {
                b.conformal_upper.clamp(lower, 1.0)
            } else {
                point
            };
            json!({
                "branch_id": b.branch_id,
                "action_type_id": b.action_type_id,
                "lower": round2(lower),
                "point": round2(point),
                "upper": round2(upper),
                "recommended": rec_id == Some(b.branch_id.as_str()),
                "converged": b.converged,
                "uncertain_edges": b.uncertain_edges,
            })
        })
        .collect();
    let abstained_unknown = rec_id.is_none()
        && causal
            .twin_simulation
            .branches
            .iter()
            .any(|b| b.uncertain_edges > 0);

    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "twin_conformal_chart",
        title_ko: String::from("디지털 트윈 Conformal 90% 위험 구간 비교"),
        title_en: String::from("Digital Twin Conformal 90% Risk Interval Comparison"),
        subtitle_ko: format!(
            "Pearl Rung 2/3 ({} → {}) · ITE {} · PN {} · PS {}",
            causal.treatment_node,
            causal.outcome_node,
            causal.rung3_individual_treatment_effect,
            causal.probability_of_necessity_est,
            causal.probability_of_sufficiency_est
        ),
        subtitle_en: format!(
            "Pearl Rung 2/3 ({} -> {}) · ITE {} · PN {} · PS {}",
            causal.treatment_node,
            causal.outcome_node,
            causal.rung3_individual_treatment_effect,
            causal.probability_of_necessity_est,
            causal.probability_of_sufficiency_est
        ),
        epistemic_rank: 3,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: vec![
            json!({"id": "compare_twin_branch", "label_ko": "브랜치 영향 재비교", "label_en": "Re-compare branches"}),
        ],
        payload: json!({
            "treatment_node": causal.treatment_node,
            "outcome_node": causal.outcome_node,
            "recommended_branch_id": causal.twin_simulation.recommended_branch_id,
            "abstained_unknown": abstained_unknown,
            "ite": causal.rung3_individual_treatment_effect,
            "pn_est": causal.probability_of_necessity_est,
            "ps_est": causal.probability_of_sufficiency_est,
            "branches": branches,
        }),
    })
}

/// Surface 4: Responsive Distribution / Metric Horizontal Bar Chart (unmeasured NEVER substituted with 0).
#[must_use]
pub fn build_metric_bar_chart_surface(
    surface_id: &str,
    title_ko: &str,
    title_en: &str,
    subtitle_ko: &str,
    subtitle_en: &str,
    items: &[MetricBarItem],
    as_of_kst: &str,
) -> Option<AgUiSurface> {
    if items.is_empty() {
        return None;
    }
    let raw_max = items
        .iter()
        .take(MAX_BAR_ITEMS)
        .filter(|i| i.measured)
        .filter_map(|i| i.value)
        .filter(|v| v.is_finite() && *v > 0.0)
        .fold(0.0_f64, f64::max);
    let axis_max = nice_axis_max(raw_max);

    let rows: Vec<Value> = items
        .iter()
        .take(MAX_BAR_ITEMS)
        .map(|i| {
            let safe_val = if i.measured {
                i.value.filter(|v| v.is_finite() && *v >= 0.0).map(round2)
            } else {
                None
            };
            let pct = safe_val
                .map(|v| round2((v / axis_max * 100.0).clamp(0.0, 100.0)))
                .unwrap_or(0.0);
            json!({
                "id": sanitize_text(&i.id, 64),
                "label": sanitize_text(&i.label, 120),
                "measured": safe_val.is_some(),
                "value": safe_val,
                "pct": if safe_val.is_some() { json!(pct) } else { Value::Null },
                "unit": sanitize_text(&i.unit, 16),
                "tone": match i.tone.as_str() {
                    "ok" | "warn" | "bad" => i.tone.as_str(),
                    _ => "neutral",
                },
                "detail": sanitize_text(&i.detail, 140),
            })
        })
        .collect();

    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "metric_bar_chart",
        title_ko: sanitize_text(title_ko, 100),
        title_en: sanitize_text(title_en, 100),
        subtitle_ko: sanitize_text(subtitle_ko, 160),
        subtitle_en: sanitize_text(subtitle_en, 160),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: vec![
            json!({"id": "ask_followup", "label_ko": "항목 상세 조회", "label_en": "Inspect item"}),
        ],
        payload: json!({
            "axis_max": axis_max,
            "ticks": [0.0, round2(axis_max * 0.5), axis_max],
            "items": rows,
        }),
    })
}

/// One measured line: the start of each time slot and the value in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetricLine {
    pub label: String,
    pub points: Vec<(String, f64)>,
}

pub const MAX_CHART_LINES: usize = 5;
pub const MAX_LINE_POINTS: usize = 400;

/// Measured values over time. A slot without a measurement is missing in `points`, never zero.
#[must_use]
pub fn build_metric_line_chart_surface(
    surface_id: &str,
    title_ko: &str,
    title_en: &str,
    unit: &str,
    lines: &[MetricLine],
    as_of_kst: &str,
) -> Option<AgUiSurface> {
    let usable: Vec<&MetricLine> = lines
        .iter()
        .filter(|l| l.points.iter().filter(|(_, v)| v.is_finite()).count() > 1)
        .collect();
    let shown = &usable[..usable.len().min(MAX_CHART_LINES)];
    let values = || shown.iter().flat_map(|l| l.points.iter().map(|(_, v)| *v)).filter(|v| v.is_finite());
    if shown.is_empty() {
        return None;
    }
    let highest = values().fold(0.0_f64, f64::max);
    let axis_max = if unit == "%" && highest > 40.0 { 100.0_f64.max(highest) } else { nice_axis_max(highest) };
    let slots: BTreeSet<&str> = shown.iter().flat_map(|l| l.points.iter().map(|(at, _)| at.as_str())).collect();
    let cut = if usable.len() > shown.len() { usable.len() - shown.len() } else { 0 };
    let (first, last) = (slots.first().copied().unwrap_or(""), slots.last().copied().unwrap_or(""));
    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "metric_line_chart",
        title_ko: sanitize_text(title_ko, 100),
        title_en: sanitize_text(title_en, 100),
        subtitle_ko: format!(
            "{first} ~ {last} (한국 시간){}",
            if cut > 0 { format!(" · 나머지 {cut}개는 그리지 않음") } else { String::new() }
        ),
        subtitle_en: format!(
            "{first} to {last} (KST){}",
            if cut > 0 { format!(" · {cut} more not drawn") } else { String::new() }
        ),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: Vec::new(),
        payload: json!({
            "unit": sanitize_text(unit, 16),
            "axis_max": axis_max,
            "slots": slots.iter().take(MAX_LINE_POINTS).collect::<Vec<_>>(),
            "lines": shown.iter().map(|l| json!({
                "label": sanitize_text(&l.label, 120),
                "points": l.points.iter().filter(|(_, v)| v.is_finite()).take(MAX_LINE_POINTS)
                    .map(|(at, v)| json!({"at": sanitize_text(at, 24), "value": round2(*v)})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
    })
}

/// The steps of one connection in order, with the step that blocks it. `way` comes from the read of Core.
#[must_use]
pub fn build_connection_path_surface(surface_id: &str, way: &Value, as_of_kst: &str) -> Option<AgUiSurface> {
    let text = |value: &Value, most: usize| sanitize_text(value.as_str().unwrap_or(""), most);
    let steps: Vec<Value> = way["steps"].as_array()?.iter().take(16).filter_map(|step| {
        let of = text(&step["of"], 40);
        let (ko, en) = match of.as_str() {
            "power" => ("전원", "Power"),
            "address" => ("주소", "Address"),
            "address ranges" => ("주소 범위", "Address ranges"),
            "public address" => ("공인 주소", "Public address"),
            "rules on the way out" => ("나가는 규칙", "Rules on the way out"),
            "rules on the way in" => ("들어오는 규칙", "Rules on the way in"),
            "rules of the appliance" => ("방화벽 자체 규칙", "Rules of the firewall"),
            "route" => ("경로", "Route"),
            "peering" => ("네트워크 연결(피어링)", "Peering"),
            "way into the service" => ("서비스 접근 설정", "Access to the service"),
            "name" => ("DNS 이름", "DNS name"),
            "real test" => ("실제 연결 시험", "Real test"),
            _ => return None,
        };
        let is = step["is"].as_str().filter(|is| ["open", "blocked"].contains(is)).unwrap_or("unknown");
        Some(json!({"label_ko": ko, "label_en": en, "is": is, "names": text(&step["names"], 120)}))
    }).collect();
    let count = |is: &str| steps.iter().filter(|step| step["is"] == is).count();
    if steps.is_empty() {
        return None;
    }
    let (ko, en) = match (count("blocked"), count("unknown")) {
        (0, 0) => (String::from("막힌 단계 없음"), String::from("No step blocks it")),
        (0, n) => (format!("막힌 단계 없음, 확인하지 못한 단계 {n}개"), format!("No step blocks it, {n} not known")),
        (n, _) => (format!("{n}개 단계에서 막힘"), format!("Blocked at {n} {}", if n == 1 { "step" } else { "steps" })),
    };
    let was_tested = way["steps"].as_array().is_some_and(|steps| steps.iter().any(|step| step["of"] == "real test"));
    let (how_ko, how_en) = match (was_tested, steps.len()) {
        (false, _) => ("저장된 설정으로 계산, 시험 통신은 하지 않음", "worked out from the settings, no test traffic was sent"),
        (true, 1) => ("실제로 연결해 확인", "checked with a real connection"),
        (true, _) => ("저장된 설정으로 계산하고 실제로 연결해 확인", "worked out from the settings and checked with a real connection"),
    };
    let what = format!("{} {}", text(&way["protocol"], 8).to_uppercase(), way["port"].as_u64().unwrap_or(0));
    let end = |one: &Value| json!({"name": text(&one["name"], 120), "address": text(&one["address"], 48)});
    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "connection_path",
        title_ko: format!("연결 경로: {ko}"),
        title_en: format!("Connection path: {en}"),
        subtitle_ko: format!("{what} · {how_ko}"),
        subtitle_en: format!("{what} · {how_en}"),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: Vec::new(),
        payload: json!({"from": end(&way["from"]), "to": end(&way["to"]), "steps": steps}),
    })
}

/// Which part calls which other part, with the calls that fail or got slow first. `way` comes from the read of Core.
#[must_use]
pub fn build_call_map_surface(surface_id: &str, way: &Value, as_of_kst: &str) -> Option<AgUiSurface> {
    let text = |value: &Value, most: usize| sanitize_text(value.as_str().unwrap_or(""), most);
    let number = |value: &Value| value.as_f64().filter(|n| n.is_finite() && *n >= 0.0);
    let all = way["calls"].as_array()?;
    let calls: Vec<Value> = all.iter().take(MAX_CALLS).filter_map(|one| {
        let (from, to) = (text(&one["from"], 80), text(&one["to"], 80));
        let is = one["is"].as_str().filter(|is| ["failing", "slow"].contains(is)).unwrap_or("fine");
        let (n, failed, p95) = (number(&one["n"])?, number(&one["failed"])?, number(&one["p95"])?);
        (!from.is_empty() && !to.is_empty()).then(|| json!({
            "from": from, "to": to, "kind": text(&one["kind"], 30), "is": is, "n": n, "failed": failed, "p95": p95, "before": number(&one["before"]),
        }))
    }).collect();
    if calls.is_empty() {
        return None;
    }
    let count = |is: &str| calls.iter().filter(|call| call["is"] == is).count();
    let (ko, en) = match (count("failing"), count("slow")) {
        (0, 0) => (String::from("실패하거나 느려진 호출 없음"), String::from("No call fails or got slow")),
        (0, n) => (format!("느린 호출 {n}개"), format!("Slow calls: {n}")),
        (n, 0) => (format!("실패하는 호출 {n}개"), format!("Failing calls: {n}")),
        (bad, slow) => (format!("실패하는 호출 {bad}개, 느린 호출 {slow}개"), format!("Failing calls: {bad}, slow: {slow}")),
    };
    let hours = way["hours"].as_u64().unwrap_or(0);
    let rest = all.len() - calls.len();
    let (rest_ko, rest_en) = if rest > 0 { (format!(" · 문제없는 호출 {rest}개 더 있음"), format!(" · {rest} more without trouble")) } else { Default::default() };
    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "call_map",
        title_ko: format!("서비스 호출 지도: {ko}"),
        title_en: format!("Service calls: {en}"),
        subtitle_ko: format!("최근 {hours}시간을 그 전 {hours}시간과 비교{rest_ko}"),
        subtitle_en: format!("The last {hours} hours beside the {hours} hours before{rest_en}"),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: Vec::new(),
        payload: json!({"calls": calls}),
    })
}

/// The steps of one request on one time line, with the step that lost the most time and the one that failed first.
/// `way` comes from the read of Core, which keeps the order and the depth of the steps.
#[must_use]
pub fn build_request_flow_surface(surface_id: &str, way: &Value, as_of_kst: &str) -> Option<AgUiSurface> {
    let text = |value: &Value, most: usize| sanitize_text(value.as_str().unwrap_or(""), most);
    let number = |value: &Value| value.as_f64().filter(|n| n.is_finite() && *n >= 0.0);
    let (whole, all) = (number(&way["whole"]).filter(|ms| *ms > 0.0)?, way["steps"].as_array()?);
    let known: Vec<(&Value, f64, f64, f64)> = all.iter().take(MAX_REQUEST_STEPS).filter_map(|one| Some((one, number(&one["start"])?, number(&one["ms"])?, number(&one["own"])?))).collect();
    let most = known.iter().map(|(.., own)| *own).fold(0.0, f64::max);
    let steps: Vec<Value> = known.iter().map(|(one, start, ms, own)| json!({
        "depth": one["depth"].as_u64().unwrap_or(0).min(12), "part": text(&one["part"], 80), "what": text(&one["what"], 200), "code": text(&one["code"], 40),
        "start": start, "ms": ms, "own": own, "failed": one["failed"] == true, "first_failed": one["first_failed"] == true, "slowest": *own > 0.0 && *own >= most,
    })).collect();
    let slowest = steps.iter().find(|step| step["slowest"] == true)?;
    let part = slowest["part"].as_str().filter(|part| !part.is_empty()).unwrap_or("?");
    let share = (most / whole * 100.0).round().min(100.0);
    let left = way["left_out"].as_u64().unwrap_or(0) + all.len().saturating_sub(steps.len()) as u64;
    let (left_ko, left_en) = if left > 0 { (format!(" · {left}단계 더 있음"), format!(" · {left} more steps")) } else { Default::default() };
    let failed = steps.iter().find(|step| step["first_failed"] == true).and_then(|step| step["part"].as_str());
    let (ko, en) = match failed {
        Some(failed) => (format!("{failed}에서 실패"), format!("failed in {failed}")),
        None => (format!("{part}에서 {share}% 걸림"), format!("{share}% of the time in {part}")),
    };
    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "request_flow",
        title_ko: format!("요청 흐름: {ko}"),
        title_en: format!("Request: {en}"),
        subtitle_ko: format!("{} 시작 · 전체 {whole} ms{left_ko}", text(&way["at"], 20)),
        subtitle_en: format!("Started {} · {whole} ms in all{left_en}", text(&way["at"], 20)),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: Vec::new(),
        payload: json!({"whole": whole, "steps": steps}),
    })
}

/// The causes that were weighed for a question, each with its verdict and the reason.
#[must_use]
pub fn build_cause_candidates_surface(surface_id: &str, causes: &[Value], as_of_kst: &str) -> Option<AgUiSurface> {
    let text = |value: &Value, most: usize| sanitize_text(value.as_str().unwrap_or(""), most);
    let rows: Vec<Value> = causes.iter().take(6).filter_map(|one| {
        let (cause, because) = (text(&one["cause"], 200), text(&one["because"], 600));
        let verdict = one["verdict"].as_str().filter(|verdict| ["yes", "no"].contains(verdict)).unwrap_or("unknown");
        (!cause.is_empty() && !because.is_empty()).then(|| json!({"cause": cause, "kind": text(&one["kind"], 20), "verdict": verdict, "because": because}))
    }).collect();
    if rows.len() < 2 {
        return None;
    }
    let count = |verdict: &str| rows.iter().filter(|row| row["verdict"] == verdict).count();
    let (yes, no, unknown) = (count("yes"), count("no"), count("unknown"));
    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "cause_candidates",
        title_ko: format!("원인 후보 {}개", rows.len()),
        title_en: format!("{} possible causes", rows.len()),
        subtitle_ko: format!("맞음 {yes} · 아님 {no} · 모름 {unknown}"),
        subtitle_en: format!("Confirmed {yes} · Ruled out {no} · Not known {unknown}"),
        epistemic_rank: 5,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: Vec::new(),
        payload: json!({"causes": rows}),
    })
}

/// The tables that a calculation gave back, with the program behind them.
#[must_use]
pub fn build_calculation_surface(surface_id: &str, sheet: &Value, as_of_kst: &str) -> Option<AgUiSurface> {
    let program = sheet["program"].as_str().filter(|text| !text.is_empty())?;
    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "calculation",
        title_ko: String::from("계산 결과"),
        title_en: String::from("Calculation"),
        subtitle_ko: String::from("네트워크가 없는 닫힌 공간에서 계산했습니다"),
        subtitle_en: String::from("Calculated in a closed space without a network"),
        epistemic_rank: 2,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: Vec::new(),
        payload: json!({"tables": sheet["tables"], "program": program}),
    })
}

/// What a look taught about the environment. The person decides whether it is kept as a note.
#[must_use]
pub fn build_lesson_surface(surface_id: &str, lesson: &Value, as_of_kst: &str) -> Option<AgUiSurface> {
    let text = |key: &str, most: usize| sanitize_text(lesson[key].as_str().unwrap_or(""), most);
    let (words, target) = (text("text", 400), text("target", 120));
    (!words.is_empty()).then(|| AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "lesson",
        title_ko: String::from("메모로 남길까요?"),
        title_en: String::from("Keep this as a note?"),
        subtitle_ko: String::from("저장하면 다음 질문부터 FDAI가 참고합니다"),
        subtitle_en: String::from("FDAI then uses it for the next questions"),
        epistemic_rank: 5,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: Vec::new(),
        payload: json!({"text": words, "target": target}),
    })
}

/// Surface 5: recorded changes per hour or day. The bars hold every change of the period, and the
/// events only name some of them.
#[must_use]
pub fn build_change_timeline_surface(
    surface_id: &str,
    period_ko: &str,
    period_en: &str,
    buckets: &[ChangeBucket],
    events: &[ChangeEvent],
    as_of_kst: &str,
) -> Option<AgUiSurface> {
    let sum = |of: fn(&ChangeBucket) -> i64| buckets.iter().map(of).sum::<i64>();
    let (created, updated, deleted) = (sum(|b| b.created), sum(|b| b.updated), sum(|b| b.deleted));
    let total = created + updated + deleted;
    if total == 0 {
        return None;
    }
    let highest = buckets
        .iter()
        .map(|b| b.created + b.updated + b.deleted)
        .max()
        .unwrap_or(0);
    let bars: Vec<Value> = buckets
        .iter()
        .map(|b| {
            json!({
                "label": sanitize_text(&b.label, 16),
                "created": b.created,
                "updated": b.updated,
                "deleted": b.deleted,
                "count": b.created + b.updated + b.deleted,
            })
        })
        .collect();
    let named: Vec<Value> = events
        .iter()
        .take(MAX_TIMELINE_EVENTS)
        .map(|e| {
            json!({
                "name": sanitize_text(&e.name, 80),
                "resource_type": sanitize_text(&e.resource_type, 64),
                "resource_group": sanitize_text(&e.resource_group, 90),
                "kind": if e.kind == "delete" { "delete" } else { "create" },
                "at": sanitize_text(&e.at, 16),
                "still_present": e.still_present,
            })
        })
        .collect();
    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "bitemporal_timeline",
        title_ko: format!("{} 리소스 변경", sanitize_text(period_ko, 40)),
        title_en: format!("Resource changes in {}", sanitize_text(period_en, 40)),
        subtitle_ko: format!("변경 {total}건 · 생성 {created} · 수정 {updated} · 삭제 {deleted} (한국 시간)"),
        subtitle_en: format!(
            "{total} changes · {created} created · {updated} updated · {deleted} deleted (KST)"
        ),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: vec![
            json!({"id": "ask_followup", "label_ko": "변경 리소스 상세 분석", "label_en": "Analyze changed resources"}),
        ],
        payload: json!({
            "changed_total": total,
            "created": created,
            "updated": updated,
            "deleted": deleted,
            "highest": highest,
            "buckets": bars,
            "events": named,
        }),
    })
}

/// Surface 6: 15-Pantheon 6-Domain Trade-Off Deliberation Matrix Surface.
#[must_use]
pub fn build_pantheon_tradeoff_surface(
    surface_id: &str,
    delib: &PantheonDeliberationMatrix,
    as_of_kst: &str,
) -> Option<AgUiSurface> {
    if delib.agents.is_empty() {
        return None;
    }
    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "pantheon_tradeoff_matrix",
        title_ko: format!("FDAI 에이전트 15종 {}대 도메인 상충 심의 차트", delib.agents.len()),
        title_en: format!("Pantheon {}-Domain Trade-Off Deliberation", delib.agents.len()),
        subtitle_ko: delib.conflict_summary_ko.clone(),
        subtitle_en: delib.conflict_summary_en.clone(),
        epistemic_rank: 5,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: vec![],
        payload: delib.to_json(),
    })
}

/// Surface 7: 7-Safeguard Closed-Loop HIL Proposal + Norns Shadow Surface.
#[must_use]
pub fn build_hil_action_surface(
    surface_id: &str,
    proposal: &SevenSafeguardActionProposal,
    norns: Option<&NornsDistilledRegoRule>,
    as_of_kst: &str,
) -> AgUiSurface {
    AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "hil_proposal_surface",
        title_ko: if proposal.constitutional_denied {
            String::from("A4 헌법적 자동 거부 · 실행 불가 (execution_authority=false)")
        } else {
            format!(
                "7대 안전장치 폐루프 제안 ({} · HIL 승인 필수)",
                proposal.risk_class
            )
        },
        title_en: if proposal.constitutional_denied {
            String::from("A4 Constitutional Auto-Deny (execution_authority=false)")
        } else {
            format!(
                "7-Safeguard Closed-Loop Proposal ({} · HIL Required)",
                proposal.risk_class
            )
        },
        subtitle_ko: proposal.action_summary.clone(),
        subtitle_en: proposal.action_summary.clone(),
        epistemic_rank: 5,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: if norns.is_some() {
            vec![
                json!({"id": "distill_norns_shadow", "label_ko": "Norns T0 Shadow Rego 저장", "label_en": "Save Norns T0 Shadow Rego"}),
            ]
        } else {
            vec![]
        },
        payload: json!({
            "proposal": proposal.to_json(),
            "norns": norns.map(NornsDistilledRegoRule::to_json),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constitutional_command_deck::{
        build_seven_safeguard_action_proposal, distill_norns_t0_rego_shadow_rule,
        run_causal_and_twin_analysis, run_real_pantheon_deliberation_with_scope,
    };

    #[test]
    fn calls_are_drawn_with_what_fails_in_the_title() {
        let call = |to: &str, is: &str, n: Value| json!({"from": "web", "to": to, "kind": "HTTP", "is": is, "n": n, "failed": 1, "p95": 20, "before": null});
        let way = |calls: Vec<Value>| json!({"hours": 3, "calls": calls});
        let drawn = build_call_map_surface("calls", &way(vec![call("orders", "failing", json!(9)), call("cache", "odd", json!(5)), call("db", "slow", json!(1)), call("", "fine", json!(1)), call("x", "fine", json!("many"))]), "KST").unwrap().to_json();
        assert_eq!((&drawn["kind"], &drawn["title_ko"]), (&json!("call_map"), &json!("서비스 호출 지도: 실패하는 호출 1개, 느린 호출 1개")));
        let calls = drawn["payload"]["calls"].as_array().unwrap();
        assert_eq!(calls.iter().map(|one| one["is"].as_str().unwrap()).collect::<Vec<_>>(), ["failing", "fine", "slow"]);
        assert!(build_call_map_surface("calls", &way(vec![]), "KST").is_none() && build_call_map_surface("calls", &Value::Null, "KST").is_none());
        let many = build_call_map_surface("calls", &way((0..30).map(|n| call(&format!("p{n}"), "fine", json!(1))).collect()), "KST").unwrap().to_json();
        assert_eq!((many["payload"]["calls"].as_array().map(Vec::len), &many["subtitle_en"]), (Some(MAX_CALLS), &json!("The last 3 hours beside the 3 hours before · 6 more without trouble")));
    }

    #[test]
    fn a_request_names_where_it_failed_or_lost_its_time() {
        let step = |part: &str, own: Value, failed: bool| json!({"depth": 1, "part": part, "what": "GET /", "start": 0, "ms": 90, "own": own, "failed": failed, "first_failed": failed, "code": "200"});
        let way = |steps: Vec<Value>| json!({"request": "1", "at": "01-02 10:00", "whole": 100, "left_out": 3, "steps": steps});
        let slow = build_request_flow_surface("r", &way(vec![step("web", json!(10), false), step("db", json!(80), false), step("odd", json!("x"), false)]), "KST").unwrap().to_json();
        assert_eq!((&slow["kind"], &slow["title_ko"], &slow["subtitle_en"]), (&json!("request_flow"), &json!("요청 흐름: db에서 80% 걸림"), &json!("Started 01-02 10:00 · 100 ms in all · 4 more steps")));
        assert_eq!((slow["payload"]["steps"].as_array().unwrap().len(), &slow["payload"]["steps"][1]["slowest"], &slow["payload"]["steps"][0]["slowest"]), (2, &json!(true), &json!(false)));
        let failed = build_request_flow_surface("r", &way(vec![step("web", json!(80), false), step("db", json!(1), true)]), "KST").unwrap().to_json();
        assert_eq!(failed["title_en"], "Request: failed in db");
        assert!(build_request_flow_surface("r", &way(vec![]), "KST").is_none() && build_request_flow_surface("r", &Value::Null, "KST").is_none());
    }

    #[test]
    fn a_connection_is_drawn_step_by_step() {
        let way = json!({"from": {"name": "app", "address": "10.0.0.4"}, "to": {"name": "db"}, "port": 5432, "protocol": "tcp", "steps": [
            {"of": "power", "is": "open", "names": "app"}, {"of": "rules on the way in", "is": "blocked", "names": "nsg-data · no-db"}, {"of": "something new", "is": "open"}, {"of": "route", "is": "?"}]});
        let drawn = build_connection_path_surface("way-1", &way, "KST").unwrap().to_json();
        assert_eq!((&drawn["title_ko"], &drawn["title_en"]), (&json!("연결 경로: 1개 단계에서 막힘"), &json!("Connection path: Blocked at 1 step")));
        assert_eq!(drawn["payload"]["steps"].as_array().map(Vec::len), Some(3), "a step without a name in both languages is not drawn");
        assert_eq!(drawn["payload"]["steps"][2]["is"], "unknown");
        assert!(build_connection_path_surface("way-1", &Value::Null, "KST").is_none());
        let tested = json!({"from": {"name": "web-1"}, "to": {"name": "db"}, "port": 5432, "protocol": "tcp", "steps": [{"of": "real test", "is": "blocked", "names": "0/3"}]});
        let tested = build_connection_path_surface("way-1", &tested, "KST").unwrap().to_json();
        assert_eq!((&tested["subtitle_ko"], &tested["payload"]["steps"][0]["label_en"]), (&json!("TCP 5432 · 실제로 연결해 확인"), &json!("Real test")));
        let causes = [json!({"cause": "a", "verdict": "yes", "because": "x"}), json!({"cause": "b", "verdict": "?", "because": "y"})];
        let drawn = build_cause_candidates_surface("causes", &causes, "KST").unwrap().to_json();
        assert_eq!((&drawn["subtitle_ko"], &drawn["payload"]["causes"][1]["verdict"]), (&json!("맞음 1 · 아님 0 · 모름 1"), &json!("unknown")));
        assert!(build_cause_candidates_surface("causes", &causes[..1], "KST").is_none());
        assert!(build_lesson_surface("lesson", &Value::Null, "KST").is_none());
        assert_eq!(build_lesson_surface("lesson", &json!({"text": "a", "target": "b"}), "KST").unwrap().to_json()["payload"], json!({"text": "a", "target": "b"}));
    }

    #[test]
    fn ag_ui_surface_zero_dep_layout_and_invariants() {
        // 1. Sugiyama-Lite 3-hop topology graph: collision-free boxes + cubic Bézier curves
        let edges = vec![
            GraphEdgeInput {
                root_id: String::from("scope/rg/providers/microsoft.network/virtualnetworks/vnet-hub"),
                from_id: String::from("scope/rg/providers/microsoft.network/virtualnetworks/vnet-hub"),
                to_id: String::from("scope/rg/providers/microsoft.network/virtualnetworks/vnet-hub/subnets/snet-app"),
                link_type: String::from("contains"),
                direction: String::from("outbound"),
                hop_depth: 1,
            },
            GraphEdgeInput {
                root_id: String::from("scope/rg/providers/microsoft.network/virtualnetworks/vnet-hub"),
                from_id: String::from("scope/rg/providers/microsoft.network/privateendpoints/pe-sql"),
                to_id: String::from("scope/rg/providers/microsoft.network/virtualnetworks/vnet-hub/subnets/snet-app"),
                link_type: String::from("attached_to"),
                direction: String::from("inbound"),
                hop_depth: 2,
            },
            GraphEdgeInput {
                root_id: String::from("scope/rg/providers/microsoft.network/virtualnetworks/vnet-hub"),
                from_id: String::from("scope/rg/providers/microsoft.network/virtualnetworks/vnet-hub/subnets/snet-app"),
                to_id: String::from("scope/rg/providers/microsoft.network/azurefirewalls/afw-core"),
                link_type: String::from("routes_to"),
                direction: String::from("outbound"),
                hop_depth: 2,
            },
        ];
        let topo = build_topology_graph_surface("topo-1", &edges, "2026-11-30 12:20 KST")
            .expect("topology surface created");
        assert!(!topo.execution_authority);
        let tj = topo.to_json();
        assert_eq!(tj["execution_authority"], false);
        let nodes = tj["payload"]["nodes"].as_array().unwrap();
        let sedges = tj["payload"]["edges"].as_array().unwrap();
        assert_eq!(nodes.len(), 4);
        assert_eq!(sedges.len(), 3);
        assert!(tj["payload"]["columns"].as_array().unwrap().len() >= 2);
        assert!(nodes[0]["icon"].as_str().unwrap().starts_with("/azure-icons/"));
        assert!(sedges[0]["path_d"].as_str().unwrap().starts_with("M "));
        assert!(sedges[0]["path_d"].as_str().unwrap().contains(" C "));
        // Verify zero node bounding-box overlap
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let ax = nodes[i]["x"].as_f64().unwrap();
                let ay = nodes[i]["y"].as_f64().unwrap();
                let aw = nodes[i]["w"].as_f64().unwrap();
                let ah = nodes[i]["h"].as_f64().unwrap();
                let bx = nodes[j]["x"].as_f64().unwrap();
                let by = nodes[j]["y"].as_f64().unwrap();
                let bw = nodes[j]["w"].as_f64().unwrap();
                let bh = nodes[j]["h"].as_f64().unwrap();
                let overlaps = ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by;
                assert!(!overlaps, "nodes {i} and {j} must not overlap");
            }
        }

        // 2. IPv4 CIDR overlap map normalization
        let overlaps = vec![CidrOverlapFinding {
            vnet_a: String::from("vnet-hub"),
            cidr_a: String::from("10.0.0.0/16"),
            vnet_b: String::from("vnet-spoke"),
            cidr_b: String::from("10.0.1.0/24"),
            relation: "contains",
            group_a: None,
            group_b: None,
        }];
        let cidr_s = build_cidr_overlap_map_surface("cidr-1", &overlaps, "2026-11-30 KST")
            .expect("cidr surface");
        let track = &cidr_s.to_json()["payload"]["tracks"][0];
        assert!(track["overlap_width_pct"].as_f64().unwrap() > 0.0);
        assert_eq!(track["relation"], "contains");
        assert_eq!(track["relation_ko"], "A가 B 포함");
        assert_eq!(track["overlap_ip_count"], 256);
        assert_eq!(track["overlap_range"], "10.0.1.0 - 10.0.1.255");

        // Extreme IPv4 CIDR bounds (/0 full internet & /32 single host) must never overflow
        let extreme_ov = vec![CidrOverlapFinding {
            vnet_a: String::from("vnet-all"),
            cidr_a: String::from("0.0.0.0/0"),
            vnet_b: String::from("vnet-host"),
            cidr_b: String::from("10.0.0.1/32"),
            relation: "contains",
            group_a: None,
            group_b: None,
        }];
        let ext_s = build_cidr_overlap_map_surface("cidr-ext", &extreme_ov, "2026-11-30 KST")
            .expect("extreme cidr surface");
        assert_eq!(ext_s.to_json()["payload"]["tracks"][0]["overlap_ip_count"], 1);
        assert_eq!(ext_s.to_json()["payload"]["tracks"][0]["a_ip_count"], 4_294_967_296_u64);

        // 3. Unmeasured-never-zero bar chart + Nice-Number axis
        assert_eq!(nice_axis_max(14.0), 20.0);
        assert_eq!(nice_axis_max(f64::NAN), 1.0);
        let bars = build_metric_bar_chart_surface(
            "bars-1",
            "리소스 상태 분포",
            "Resource State Distribution",
            "실측 기준",
            "Measured",
            &[
                MetricBarItem {
                    id: String::from("ok"),
                    label: String::from("정상"),
                    value: Some(18.0),
                    measured: true,
                    unit: String::from("건"),
                    tone: String::from("ok"),
                    detail: String::new(),
                },
                MetricBarItem {
                    id: String::from("unm"),
                    label: String::from("외부 텔레메트리"),
                    value: None,
                    measured: false,
                    unit: String::from("건"),
                    tone: String::from("neutral"),
                    detail: String::from("미수집"),
                },
            ],
            "2026-11-30 KST",
        )
        .expect("bar surface");
        let bj = bars.to_json();
        assert_eq!(bj["payload"]["axis_max"], 20.0);
        assert_eq!(bj["payload"]["items"][1]["measured"], false);
        assert!(bj["payload"]["items"][1]["value"].is_null());

        // Every change is in the totals, whatever the named events show.
        let day = |label: &str, created, updated, deleted| ChangeBucket {
            label: label.to_string(),
            created,
            updated,
            deleted,
        };
        let deleted = ChangeEvent { name: "vm-old".into(), kind: "delete".into(), ..Default::default() };
        let timeline = |buckets: &[ChangeBucket]| {
            build_change_timeline_surface("c", "최근 2일", "the last 2 days", buckets, &[deleted.clone()], "KST")
        };
        let changes = timeline(&[day("12-25", 1, 30, 4), day("12-26", 2, 0, 3)]).expect("timeline").to_json();
        assert_eq!(changes["payload"]["changed_total"], 40);
        assert_eq!(changes["payload"]["highest"], 35);
        assert_eq!(changes["payload"]["events"][0]["kind"], "delete");
        assert!(timeline(&[day("12-26", 0, 0, 0)]).is_none());

        // 4. Twin Conformal, Pantheon, HIL A4 denial & Action whitelist
        let causal = run_causal_and_twin_analysis("CIDR 중복 영향", 14, 9, 19);
        let twin_s = build_twin_conformal_chart_surface("twin-1", &causal, "2026-11-30 KST")
            .expect("twin surface");
        assert_eq!(twin_s.to_json()["payload"]["branches"].as_array().unwrap().len(), 3);

        let delib = run_real_pantheon_deliberation_with_scope("Network", 14, 9, 19, false, 20);
        let p_s = build_pantheon_tradeoff_surface("pantheon-1", &delib, "2026-11-30 KST")
            .expect("pantheon surface");
        assert_eq!(p_s.to_json()["payload"]["agents"].as_array().unwrap().len(), 6);

        let a4_prop = build_seven_safeguard_action_proposal("rg-prod", "delete all", 50, "A4");
        let norns = distill_norns_t0_rego_shadow_rule("cidr-guard", "CIDR Guard", "vnet", "count > 0");
        let hil_s = build_hil_action_surface("hil-1", &a4_prop, Some(&norns), "2026-11-30 KST");
        assert_eq!(hil_s.to_json()["payload"]["proposal"]["constitutional_denied"], true);
        assert_eq!(hil_s.to_json()["execution_authority"], false);

        assert!(validate_ag_ui_action("expand_hop").is_ok());
        assert!(validate_ag_ui_action("execute_delete_vm").is_err());
    }

    #[test]
    fn topology_graph_3zone_parent_seed_child_and_arm_kind_classification() {
        // 1. ARM path segment priority: disks & runcommands under a worker/VM name must not become `vm`
        assert_eq!(
            classify_node_kind("/subscriptions/s/resourcegroups/rg/providers/microsoft.compute/disks/avatar-worker-01-os"),
            "disk"
        );
        assert_eq!(
            classify_node_kind("/subscriptions/s/resourcegroups/rg/providers/microsoft.compute/virtualmachines/vm-fdai-ci/runcommands/fdai-ci-register"),
            "run_command"
        );
        assert_eq!(
            classify_node_kind("scope-ddcc51d93c16973d/resource-group/rg-fdaiaks-dev-wus2"),
            "rg",
            "Resource Group whose name contains `aks` must still classify as `rg`"
        );
        assert_eq!(
            classify_node_kind("scope-ddcc51d93c16973d/resource-group/rg-fdai-vm-private-access-wus2"),
            "rg",
            "Resource Group whose name contains `vm` must still classify as `rg`"
        );
        assert_eq!(
            classify_node_kind("scope-s/resource-group/rg-x/providers/microsoft.network/privateendpoints/pe-db/privatednszonegroups/default"),
            "dns",
            "Private DNS zone group under Private Endpoint must classify as `dns`"
        );
        assert_eq!(
            short_node_label("scope-s/resource-group/rg-x/providers/microsoft.network/privateendpoints/pe-db/privatednszonegroups/default"),
            "privatednszonegroups/default"
        );
        assert_eq!(
            classify_node_kind("/subscriptions/s/resourcegroups/rg/providers/microsoft.dbforpostgresql/flexibleservers/psql-fdai-dev-wus3"),
            "postgres"
        );

        // 2. 3-Zone directional layout: Parent RG (left) -> Seed DB (center) -> Direct PE (right)
        let db_id = "/subscriptions/s/resourcegroups/rg-db/providers/microsoft.dbforpostgresql/flexibleservers/psql-fdai-dev";
        let rg_id = "rg/rg-db";
        let pe_id = "/subscriptions/s/resourcegroups/rg-db/providers/microsoft.network/privateendpoints/pe-psql-fdai-dev";
        let edges = vec![
            GraphEdgeInput {
                root_id: db_id.to_string(),
                from_id: rg_id.to_string(),
                to_id: db_id.to_string(),
                link_type: "contains".to_string(),
                direction: "inbound".to_string(),
                hop_depth: 1,
            },
            GraphEdgeInput {
                root_id: db_id.to_string(),
                from_id: pe_id.to_string(),
                to_id: db_id.to_string(),
                link_type: "private_endpoint_to".to_string(),
                direction: "inbound".to_string(),
                hop_depth: 1,
            },
            // Redundant transitive RG -> PE shortcut at hop 2 should be suppressed
            GraphEdgeInput {
                root_id: db_id.to_string(),
                from_id: rg_id.to_string(),
                to_id: pe_id.to_string(),
                link_type: "contains".to_string(),
                direction: "outbound".to_string(),
                hop_depth: 2,
            },
        ];
        let surf = build_topology_graph_surface("topo-db-3zone", &edges, "2026-11-30 KST")
            .expect("3-zone topology surface");
        let j = surf.to_json();
        let nodes = j["payload"]["nodes"].as_array().unwrap();
        let sedges = j["payload"]["edges"].as_array().unwrap();
        assert_eq!(nodes.len(), 3);
        assert_eq!(sedges.len(), 2, "redundant hop-2 RG->PE contains shortcut must be suppressed");

        let find_node = |id: &str| nodes.iter().find(|n| n["id"].as_str() == Some(id)).unwrap();
        let n_rg = find_node(rg_id);
        let n_db = find_node(db_id);
        let n_pe = find_node(pe_id);
        assert_eq!(n_rg["zone"], "parent");
        assert_eq!(n_db["zone"], "seed");
        assert_eq!(n_pe["zone"], "direct");
        assert!(n_rg["x"].as_f64().unwrap() < n_db["x"].as_f64().unwrap());
        assert!(n_db["x"].as_f64().unwrap() < n_pe["x"].as_f64().unwrap());
        assert_eq!(n_db["kind"], "postgres");
        assert_eq!(n_pe["kind"], "pe");

        // Three relations of one kind around one resource share one label.
        let fan: Vec<GraphEdgeInput> = ["ca-a", "ca-b", "ca-c", "ca-d"]
            .iter()
            .map(|app| GraphEdgeInput {
                root_id: db_id.to_string(),
                from_id: (*app).to_string(),
                to_id: db_id.to_string(),
                link_type: "depends_on".to_string(),
                direction: "inbound".to_string(),
                hop_depth: 1,
            })
            .collect();
        let fan = build_topology_graph_surface("topo-fan", &fan, "").expect("fan").to_json();
        let fan = fan["payload"]["edges"].as_array().unwrap();
        assert_eq!(fan.iter().filter(|e| e["label_shared"] == true).count(), 3);

        // Edge Korean/English localized labels must be emitted
        assert!(sedges.iter().any(|e| e["label_ko"] == "포함" && e["label_en"] == "contains"));
        assert!(sedges.iter().any(|e| e["label_ko"] == "PE 연결" && e["label_en"] == "private EP"));
    }
}

