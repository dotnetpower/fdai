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
pub const MAX_BAR_ITEMS: usize = 16;
pub const MAX_CIDR_TRACKS: usize = 16;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitemporalChangeInput {
    pub id: String,
    pub name: String,
    pub resource_type: String,
    pub recorded_at: String,
    pub valid_at: String,
    pub change_kind: String,
    pub revision: i64,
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
#[must_use]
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
    } else if low.contains("/workload/") || low.contains("/ns/") {
        "aks"
    } else if low.contains("managedclusters") || low.contains("aks") {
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
        "disk" => "/azure-icons/storage-account.svg",
        "run_command" => "/azure-icons/resource-graph.svg",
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
        "policy" => "/azure-icons/alerts.svg",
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
        if idx > 0 && (s.len() - idx) % 3 == 0 {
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

/// Surface 1: Pure-Rust Sugiyama-Lite Layered Topology Graph (Hop 0..3, Barycenter crossing
/// reduction, collision-free node boxes, and precomputed cubic Bézier SVG curves).
#[must_use]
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

    const NODE_W: f64 = 232.0;
    const NODE_H: f64 = 52.0;
    const COL_GAP: f64 = 304.0;
    const ROW_GAP: f64 = 70.0;
    const PAD_X: f64 = 24.0;
    const HEADER_H: f64 = 42.0;
    const PAD_Y: f64 = 22.0;

    let max_rows = active_cols.iter().map(|(_, c)| c.len()).max().unwrap_or(1);
    let vb_w = round2(PAD_X * 2.0 + (active_cols.len().saturating_sub(1) as f64) * COL_GAP + NODE_W);
    let vb_h = round2(
        (HEADER_H + PAD_Y * 2.0 + (max_rows.saturating_sub(1) as f64) * ROW_GAP + NODE_H)
            .max(210.0),
    );

    let mut pos_map: BTreeMap<String, (f64, f64, usize)> = BTreeMap::new();
    let mut node_values: Vec<Value> = Vec::new();
    let mut col_headers: Vec<Value> = Vec::new();
    for (col_idx, (slot_layer, col_nodes)) in active_cols.iter().enumerate() {
        let col_height = (col_nodes.len().saturating_sub(1) as f64) * ROW_GAP + NODE_H;
        let top_offset =
            HEADER_H + PAD_Y + ((vb_h - HEADER_H - PAD_Y * 2.0 - col_height).max(0.0) / 2.0);
        let x = round2(PAD_X + (col_idx as f64) * COL_GAP);
        let (hdr_ko, hdr_en, zone_slug, zone_ko, zone_en, display_hop) = match slot_layer {
            0 => ("상위 소속", "Parent Scope", "parent", "상위 소속", "Parent", 1_usize),
            1 => ("핵심 대상", "Target (Seed)", "seed", "핵심 대상", "Target", 0_usize),
            2 => ("직접 연결 (1-Hop)", "Direct (1-Hop)", "direct", "직접 연결", "Direct", 1_usize),
            3 => ("연쇄 영향 (2-Hop)", "2-Hop Impact", "impact", "연쇄 영향", "2-Hop", 2_usize),
            _ => ("확장 범위 (3-Hop)", "3-Hop Scope", "scope", "확장 범위", "3-Hop", 3_usize),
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
            let y = round2(top_offset + (row_idx as f64) * ROW_GAP);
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
                "h": NODE_H,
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
            (fx + NODE_W, fy + NODE_H / 2.0, tx, ty + NODE_H / 2.0)
        } else if fx > tx {
            (fx, fy + NODE_H / 2.0, tx + NODE_W, ty + NODE_H / 2.0)
        } else {
            (fx + NODE_W, fy + NODE_H / 2.0, tx + NODE_W, ty + NODE_H / 2.0)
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

    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "topology_graph",
        title_ko: format!(
            "3-hop 리소스 관계 그래프 ({}개 노드 · {}개 연결)",
            node_values.len(),
            edge_values.len()
        ),
        title_en: format!(
            "3-Hop Resource Relationship Graph ({} nodes · {} links)",
            node_values.len(),
            edge_values.len()
        ),
        subtitle_ko: String::from(
            "PostgreSQL ontology_link 양방향 실측 · 노드 클릭 시 3-hop 확장 또는 심층 질문",
        ),
        subtitle_en: String::from(
            "Grounded bidirectional ontology_link traversal · click any node to expand or drill down",
        ),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: vec![
            json!({"id": "expand_hop", "label_ko": "선택 노드 3-hop 재탐색", "label_en": "Re-center 3-hop graph"}),
            json!({"id": "ask_followup", "label_ko": "선택 노드 심층 질문", "label_en": "Ask about selected node"}),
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
                format!("{} – {}", u32_to_ipv4(ov_start_u), u32_to_ipv4(ov_end_u)),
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
            "vnet_a": sanitize_text(&ov.vnet_a, 64),
            "cidr_a": sanitize_text(&ov.cidr_a, 32),
            "a_range": format!("{} – {}", u32_to_ipv4(a_start), u32_to_ipv4(a_end)),
            "a_ip_count": a_ips,
            "a_ip_count_fmt": format_with_commas(a_ips),
            "vnet_b": sanitize_text(&ov.vnet_b, 64),
            "cidr_b": sanitize_text(&ov.cidr_b, 32),
            "b_range": format!("{} – {}", u32_to_ipv4(b_start), u32_to_ipv4(b_end)),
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
                "label": sanitize_text(&i.label, 64),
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

/// Surface 5: Bitemporal (`valid_at` x `recorded_at`) 24h Topology Diff Timeline.
#[must_use]
pub fn build_bitemporal_timeline_surface(
    surface_id: &str,
    window_hours: i64,
    changed_total: usize,
    newly_recorded: usize,
    multi_revision_total: usize,
    changes: &[BitemporalChangeInput],
    as_of_kst: &str,
) -> Option<AgUiSurface> {
    if changed_total == 0 && changes.is_empty() {
        return None;
    }
    let mut hour_buckets: BTreeMap<String, usize> = BTreeMap::new();
    let mut events: Vec<Value> = Vec::new();
    for ch in changes.iter().take(16) {
        let bucket = ch
            .valid_at
            .get(11..13)
            .map(|h| format!("{h}:00"))
            .unwrap_or_else(|| String::from("00:00"));
        *hour_buckets.entry(bucket.clone()).or_insert(0) += 1;
        events.push(json!({
            "id": sanitize_text(&ch.id, 140),
            "name": sanitize_text(&ch.name, 64),
            "resource_type": sanitize_text(&ch.resource_type, 48),
            "valid_at": sanitize_text(&ch.valid_at, 32),
            "recorded_at": sanitize_text(&ch.recorded_at, 32),
            "change_kind": if ch.change_kind == "created" { "created" } else { "updated" },
            "revision": ch.revision.max(1),
            "bucket": bucket,
        }));
    }
    let max_bucket = hour_buckets.values().copied().max().unwrap_or(1) as f64;
    let spark: Vec<Value> = hour_buckets
        .into_iter()
        .map(|(label, count)| {
            json!({
                "label": label,
                "count": count,
                "pct": round2((count as f64 / max_bucket * 100.0).clamp(8.0, 100.0)),
            })
        })
        .collect();

    Some(AgUiSurface {
        surface_id: sanitize_text(surface_id, 64),
        kind: "bitemporal_timeline",
        title_ko: format!(
            "이중시간({}h) 토폴로지 변경 타임라인 ({}건)",
            window_hours.clamp(1, 168),
            changed_total
        ),
        title_en: format!(
            "Bitemporal ({}h) Topology Change Timeline ({} changes)",
            window_hours.clamp(1, 168),
            changed_total
        ),
        subtitle_ko: format!(
            "신규 기록 {newly_recorded}건 · 다중 리비전 누적 {multi_revision_total}건 (valid_at × recorded_at)"
        ),
        subtitle_en: format!(
            "Newly recorded {newly_recorded} · multi-revision total {multi_revision_total} (valid_at x recorded_at)"
        ),
        epistemic_rank: 7,
        as_of_kst: sanitize_text(as_of_kst, 40),
        execution_authority: false,
        actions: vec![
            json!({"id": "ask_followup", "label_ko": "변경 리소스 상세 분석", "label_en": "Analyze changed resources"}),
        ],
        payload: json!({
            "window_hours": window_hours.clamp(1, 168),
            "changed_total": changed_total,
            "newly_recorded": newly_recorded,
            "multi_revision_total": multi_revision_total,
            "buckets": spark,
            "events": events,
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
        title_ko: format!("15-판테온 {}대 도메인 상충 심의 차트", delib.agents.len()),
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
        }];
        let cidr_s = build_cidr_overlap_map_surface("cidr-1", &overlaps, "2026-11-30 KST")
            .expect("cidr surface");
        let track = &cidr_s.to_json()["payload"]["tracks"][0];
        assert!(track["overlap_width_pct"].as_f64().unwrap() > 0.0);
        assert_eq!(track["relation"], "contains");
        assert_eq!(track["relation_ko"], "A가 B 포함");
        assert_eq!(track["overlap_ip_count"], 256);
        assert_eq!(track["overlap_range"], "10.0.1.0 – 10.0.1.255");

        // Extreme IPv4 CIDR bounds (/0 full internet & /32 single host) must never overflow
        let extreme_ov = vec![CidrOverlapFinding {
            vnet_a: String::from("vnet-all"),
            cidr_a: String::from("0.0.0.0/0"),
            vnet_b: String::from("vnet-host"),
            cidr_b: String::from("10.0.0.1/32"),
            relation: "contains",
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

        // Edge Korean/English localized labels must be emitted
        assert!(sedges.iter().any(|e| e["label_ko"] == "포함" && e["label_en"] == "contains"));
        assert!(sedges.iter().any(|e| e["label_ko"] == "PE 연결" && e["label_en"] == "private EP"));
    }
}

