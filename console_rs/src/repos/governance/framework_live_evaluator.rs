//! Deterministic live framework control evaluator and canonical scope resolver.
//!
//! Evaluates technical controls across MCSB, CAF, WARA, WAF, ALZ Review, Go-Live, CASA,
//! Mission-Critical, FinOps, and DevOps directly against live measured PostgreSQL projections
//! (`ontology_resource` ARM properties, `ontology_finding`, and Subscription Shield outcomes).
//!
//! Honesty invariants:
//! - Never fabricates `auto_compliant` when target resources or required ARM properties are absent.
//! - Never classifies subscription-wide organizational/governance controls as `not_in_scope`.
//! - Only emits `not_in_scope` when a control explicitly targets concrete Azure service type(s)
//!   that have zero live instances in the measured subscription inventory.

use super::catalog_documents::{
    compute_hint_canon_mask, compute_resource_canon_mask, BaselineRuleOutcome,
    GovernanceOntologyIndex,
};
use super::cve_scope_precision::contains_word_token;
use super::framework_property_check::{select_property_check, PropertyCheck};
use super::rules_evaluation::SubscriptionShieldLiveRuleOutcome;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub(super) struct LiveControlEvaluation {
    pub(super) violated: i64,
    pub(super) compliant: i64,
    pub(super) abstained: i64,
    pub(super) sample_violated: Vec<String>,
    pub(super) sample_compliant: Vec<String>,
    pub(super) sample_abstained: Vec<String>,
    pub(super) observed_by_agent: &'static str,
    pub(super) summary_reason_ko: String,
}

/// Known canonical Azure resource-type prefixes that legitimately identify a target service
/// inside a rule ID (e.g. `object-storage.https-only.required`, `postgresql-server.high-availability`).
const CANONICAL_RULE_RESOURCE_PREFIXES: &[&str] = &[
    "object-storage",
    "secret-store",
    "postgresql-server",
    "kubernetes-cluster",
    "kubernetes-node-pool",
    "container-registry",
    "compute",
    "network",
    "disk",
    "log-workspace",
    "managed-identity",
    "app-service",
    "api-gateway",
    "service-bus",
    "event-hub",
    "event-grid",
    "cache",
    "cosmos",
    "mysql",
    "sql-database",
    "sql-server",
    "bastion",
    "firewall",
    "application-gateway",
    "frontdoor",
    "cdn",
    "ai-project",
    "llm-endpoint",
    "llm-model-deployment",
    "action-group",
    "logic-app",
    "workflow",
    "vm-scale-set",
    "private-endpoint",
];

/// Extract ONLY genuine Azure resource type hints from rule IDs and control text.
///
/// Unlike the previous naive implementation that inserted arbitrary `rid.split('.').next()` tokens
/// (such as `adoption-delivery-procedure`, `compliance`, `gs-1`, `mcsb-am-1-control-evidence`,
/// `CAF:ready`, `WAF:SE:01`) as fake resource types, this function only emits canonical resource
/// type identifiers so organizational/governance controls are never misclassified as `not_in_scope`.
pub(super) fn extract_canonical_resource_hints(
    linked_rules: &[String],
    area: &str,
    title: &str,
    azure_service: &str,
) -> Vec<String> {
    let mut hints = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |h: &str| {
        let low = h.trim().to_ascii_lowercase();
        if !low.is_empty() && seen.insert(low.clone()) {
            hints.push(low);
        }
    };

    for rid in linked_rules {
        let low = rid.trim().to_ascii_lowercase();
        if low.is_empty() {
            continue;
        }
        // Skip framework cross-references and manual evidence IDs completely.
        if low.starts_with("mcsb-")
            || low.starts_with("mcsb:")
            || low.starts_with("caf:")
            || low.starts_with("waf:")
            || low.starts_with("compliance.")
            || low.ends_with("-procedure")
            || low.ends_with("-approval")
            || low.ends_with("-evidence")
            || low.ends_with("-observation")
        {
            continue;
        }
        if let Some(first) = low.split('.').next() {
            if CANONICAL_RULE_RESOURCE_PREFIXES.contains(&first) {
                if first == "compute" || first == "network" || first == "workflow" {
                    let parts: Vec<&str> = low.split('.').take(2).collect();
                    if parts.len() == 2 && !parts[1].is_empty() {
                        add(&format!("{}.{}", parts[0], parts[1]));
                    }
                } else {
                    add(first);
                }
            }
        }
        add_keyword_hints(&low, &mut add);
    }

    let svc_low = azure_service.trim().to_ascii_lowercase();
    if !svc_low.is_empty() {
        add_keyword_hints(&svc_low, &mut add);
    }

    let blob = format!("{area} {title}").to_ascii_lowercase();
    add_keyword_hints(&blob, &mut add);

    hints
}

fn add_keyword_hints(text: &str, add: &mut impl FnMut(&str)) {
    // Ordered carefully so specific services (Oracle, AVS, AVD, Cosmos, MySQL, Azure SQL,
    // APIM, Service Bus, Event Hub, ExpressRoute, VPN, Bastion, Firewall, Front Door, Redis)
    // map to distinct canonical buckets without colliding with PostgreSQL or generic VNet.
    let patterns: &[(&[&str], &str)] = &[
        (&["oracle database", "odaa", "oracle@azure"], "oracle-db"),
        (&["azure vmware", "vsan", "avs private"], "avs-privatecloud"),
        (
            &[
                "virtual desktop",
                "host pool",
                "fslogix",
                "avd",
                "session host",
            ],
            "avd-hostpool",
        ),
        (&["databricks"], "databricks"),
        (&["cosmos db", "cosmosdb", "documentdb"], "cosmos-db"),
        (&["mysql", "dbformysql"], "mysql-server"),
        (&["mariadb"], "mysql-server"),
        (
            &["azure sql", "sql database", "sql managed instance", "mssql"],
            "sql-database",
        ),
        (&["postgresql", "postgres", "dbforpostgresql"], "postgresql-server"),
        (
            &[
                "kubernetes",
                "aks",
                "nodepool",
                "node pool",
                "managedcluster",
            ],
            "kubernetes-cluster",
        ),
        (
            &["container registry", "container registries", "containerregistry", "acr", "anonymous pull"],
            "container-registry",
        ),
        (&["container app", "containerapps"], "compute.container-app"),
        (
            &["function app", "azure functions", "compute.function"],
            "compute.function",
        ),
        (&["app service", "web app", "webapp"], "app-service"),
        (
            &["api management", "apim", "api-gateway"],
            "api-gateway",
        ),
        (&["service bus", "servicebus"], "service-bus"),
        (&["event hub", "eventhub"], "event-hub"),
        (&["event grid", "eventgrid"], "event-grid"),
        (&["redis", "azure cache"], "cache-redis"),
        (&["logic app", "logicapp"], "workflow.logic-app"),
        (&["key vault", "keyvault", "secret-store"], "secret-store"),
        (
            &["storage account", "object-storage", "blob storage", "azure files"],
            "object-storage",
        ),
        (
            &["openai", "aoai", "cognitive services", "ai foundry"],
            "llm-endpoint",
        ),
        (
            &[
                "front door",
                "frontdoor",
                "frontdoorwebapplicationfirewallpolicies",
                "azure cdn",
                "cdn profile",
            ],
            "cdn-frontdoor",
        ),
        (&["application gateway", "app gateway"], "application-gateway"),
        (&["azure firewall"], "azure-firewall"),
        (&["bastion"], "bastion"),
        (
            &[
                "vpn gateway",
                "vpn site",
                "expressroute",
                "expressroutecircuit",
                "expressroutegateway",
                "expressrouteport",
                "virtual wan",
            ],
            "vpn-gateway",
        ),
        (&["load balancer", "loadbalancer"], "network.load-balancer"),
        (&["nat gateway", "natgateway"], "network.nat-gateway"),
        (&["private endpoint", "privatelink"], "private-endpoint"),
        (
            &["network security group", "nsg", "network.nsg"],
            "network.nsg",
        ),
        (&["ddos protection", "virtual network", "vnet"], "network.vnet"),
        (&["public ip", "publicip", "publicipaddresses"], "network.public-ip"),
        (
            &["scale set", "vmss", "virtualmachinescaleset"],
            "vm-scale-set",
        ),
        (
            &["virtual machine", "compute.vm", "vm sku", "vm boot"],
            "compute.vm",
        ),
        (&["managed disk", "os disk", "data disk"], "disk"),
        (
            &[
                "log analytics",
                "log-workspace",
                "application insights",
                "azure monitor",
            ],
            "log-workspace",
        ),
    ];

    for (needles, canon) in patterns {
        if needles.iter().any(|n| names_service(text, n)) {
            add(canon);
        }
    }
}

/// Matches a service name as a whole word, singular or plural. "acr" never matches "across".
fn names_service(text: &str, name: &str) -> bool {
    contains_word_token(text, name) || contains_word_token(text, &format!("{name}s"))
}

/// Compares a declared Azure type with an inventory type by whole path segments, so `disk` does
/// not match `disk-snapshot` and `vm` does not match `compute.vm-extension`.
fn is_same_service_type(resource_type_low: &str, declared_low: &str) -> bool {
    resource_type_low == declared_low
        || (!declared_low.contains(['/', '.'])
            && resource_type_low
                .split(['/', '.'])
                .any(|segment| segment == declared_low))
}

/// Checks whether a Go-Live / CSA `azure_service_types` list matches any live resource in
/// `onto_index` using canonical bucket matching rather than brittle raw string comparison.
pub(super) fn service_types_match_inventory(
    svc_types: &[String],
    onto_index: &GovernanceOntologyIndex,
) -> Option<bool> {
    if svc_types.is_empty() || !onto_index.db_measured || onto_index.resources.is_empty() {
        return None;
    }
    let mut hint_mask = 0u64;
    let mut clean_types: Vec<String> = Vec::with_capacity(svc_types.len());
    for raw in svc_types {
        let low = raw.trim().to_ascii_lowercase();
        if low.is_empty() || low == "all" || low == "azure.resource" {
            continue;
        }
        hint_mask |= compute_hint_canon_mask(&low);
        clean_types.push(low);
    }
    if clean_types.is_empty() {
        return None;
    }
    let matched = onto_index.resources.iter().enumerate().any(|(i, res)| {
        let res_mask = onto_index
            .canon_masks
            .get(i)
            .copied()
            .unwrap_or_else(|| compute_resource_canon_mask(&res.resource_type_low));
        (hint_mask != 0 && (res_mask & hint_mask) != 0)
            || clean_types
                .iter()
                .any(|st| is_same_service_type(&res.resource_type_low, st))
    });
    Some(matched)
}

/// Returns true when the control represents an organizational, process, governance, or
/// architectural decision that cannot be authoritatively verified from Azure ARM APIs alone.
pub(super) fn is_pure_organizational_control(
    framework_key: &str,
    control_id: &str,
    title: &str,
    area: &str,
    automation_tier: &str,
    type_hints: &[String],
) -> bool {
    let fw = framework_key.to_ascii_lowercase();
    let cid = control_id.to_ascii_lowercase();
    let blob = format!("{area} {title}").to_ascii_lowercase();

    if matches!(fw.as_str(), "casa" | "waf-maturity" | "finops" | "devops")
        && automation_tier == "manual_evidence"
    {
        return true;
    }
    if fw == "caf"
        && matches!(
            cid.as_str(),
            "strategy" | "plan" | "adopt" | "landing-zone.billing-tenant" | "landing-zone.platform-automation-devops"
        )
    {
        return true;
    }
    if fw == "alz-review"
        && matches!(cid.as_str(), "alz:01" | "alz:02" | "alz:03" | "alz:04" | "alz:06")
    {
        return true;
    }

    let org_keywords = [
        "operating model",
        "billing arrangement",
        "shared responsibility",
        "financial responsibility",
        "culture",
        "cost model",
        "threat modeling",
        "security roles",
        "governance, risk",
        "grc",
        "dr drill",
        "regularly test backup",
        "failover guidelines",
        "bcdr plan",
        "incident response",
        "emergency access",
        "sprint",
        "backlog",
        "agile",
        "training",
        "educate",
        "strategy",
        "organization",
        "maturity level",
    ];
    if type_hints.is_empty() && org_keywords.iter().any(|k| blob.contains(k)) {
        return true;
    }
    false
}

/// Produces a crisp, honest plain-Korean explanation for why a control requires human
/// verification or additional evidence collection.
pub(super) fn build_unobservable_reason_ko(
    is_org_control: bool,
    obs_tier: &str,
    matched_count: usize,
) -> String {
    if is_org_control {
        "클라우드 리소스 API만으로 자동 판정할 수 없는 조직·절차·의사결정 통제입니다. 담당자 확인 또는 정책·훈련 증적이 필요합니다.".to_string()
    } else if obs_tier == "partially_observed" || matched_count > 0 {
        format!(
            "구독 내 대상 리소스 {matched_count}건은 확인되었으나, 이 기준의 세부 설정·운영 이력 속성이 아직 자동 수집되지 않아 추가 관측 또는 담당자 확인이 필요합니다."
        )
    } else {
        "연계 규칙의 자동 관측 결과가 아직 수집되지 않아 추가 텔레메트리 연동 또는 담당자 확인이 필요합니다.".to_string()
    }
}

pub(super) struct LiveEvalContext<'a> {
    pub(super) framework_key: &'a str,
    pub(super) control_id: &'a str,
    pub(super) title: &'a str,
    pub(super) area: &'a str,
    pub(super) onto_index: &'a GovernanceOntologyIndex,
    pub(super) baseline_outcomes: &'a HashMap<String, BaselineRuleOutcome>,
    pub(super) shield_outcomes: &'a HashMap<String, SubscriptionShieldLiveRuleOutcome>,
}

/// Evaluates technical controls directly against real live `ontology_resource` ARM properties,
/// live `ontology_finding` baseline outcomes, and Subscription Shield outcomes.
pub(super) fn evaluate_framework_control_live(
    ctx: &LiveEvalContext<'_>,
) -> Option<LiveControlEvaluation> {
    let onto_index = ctx.onto_index;
    let baseline_outcomes = ctx.baseline_outcomes;
    let shield_outcomes = ctx.shield_outcomes;
    if !onto_index.db_measured || onto_index.resources.is_empty() {
        return None;
    }

    let fw = ctx.framework_key.to_ascii_lowercase();
    let cid = ctx.control_id.to_ascii_lowercase();

    // 1. Direct MCSB control evaluators backed by live ARM properties & findings
    if fw == "mcsb" {
        if let Some(ev) = evaluate_mcsb_control(&cid, onto_index, baseline_outcomes, shield_outcomes) {
            return Some(ev);
        }
    }

    // 2. Direct CAF control evaluators backed by live inventory, tags, logging, NSG, and shield
    if fw == "caf" {
        if let Some(ev) = evaluate_caf_control(&cid, onto_index, baseline_outcomes, shield_outcomes) {
            return Some(ev);
        }
    }

    // 3. Direct WAF / ALZ / Go-Live / Mission-Critical technical control evaluators
    if matches!(fw.as_str(), "waf" | "alz-review" | "golive" | "mission-critical") {
        if let Some(ev) = evaluate_architecture_control(&fw, &cid, onto_index, baseline_outcomes) {
            return Some(ev);
        }
    }

    // 4. Property checks selected by the exact service and property the control names
    evaluate_resource_property_check(ctx.area, ctx.title, onto_index, baseline_outcomes)
}

fn arm_props<'a>(onto_index: &'a GovernanceOntologyIndex, idx: usize) -> Option<&'a Value> {
    let raw = onto_index.live_props.get(&idx)?;
    raw.get("properties").filter(|v| v.is_object()).or(Some(raw))
}

fn top_props<'a>(onto_index: &'a GovernanceOntologyIndex, idx: usize) -> Option<&'a Value> {
    onto_index.live_props.get(&idx)
}

fn resources_of_type<'a>(
    onto_index: &'a GovernanceOntologyIndex,
    rt_needles: &[&str],
) -> Vec<(usize, &'a super::catalog_documents::ObservedOntologyResource)> {
    onto_index
        .resources
        .iter()
        .enumerate()
        .filter(|(_, r)| rt_needles.contains(&r.resource_type_low.as_str()))
        .collect()
}

fn eval_predicate_over_resources(
    onto_index: &GovernanceOntologyIndex,
    rt_needles: &[&str],
    agent: &'static str,
    reason_ko: &str,
    mut check: impl FnMut(usize, &Value, &Value) -> Option<bool>,
) -> Option<LiveControlEvaluation> {
    let targets = resources_of_type(onto_index, rt_needles);
    if targets.is_empty() {
        return None;
    }
    let mut violated = 0i64;
    let mut compliant = 0i64;
    let mut abstained = 0i64;
    let mut sample_violated = Vec::new();
    let mut sample_compliant = Vec::new();
    let mut sample_abstained = Vec::new();

    for (idx, res) in targets {
        let Some(top) = top_props(onto_index, idx) else {
            abstained += 1;
            if sample_abstained.len() < 8 {
                sample_abstained.push(res.id.clone());
            }
            continue;
        };
        let inner = arm_props(onto_index, idx).unwrap_or(top);
        match check(idx, top, inner) {
            Some(true) => {
                compliant += 1;
                if sample_compliant.len() < 12 {
                    sample_compliant.push(res.id.clone());
                }
            }
            Some(false) => {
                violated += 1;
                if sample_violated.len() < 12 {
                    sample_violated.push(res.id.clone());
                }
            }
            None => {
                abstained += 1;
                if sample_abstained.len() < 8 {
                    sample_abstained.push(res.id.clone());
                }
            }
        }
    }

    if violated == 0 && compliant == 0 {
        return None;
    }

    Some(LiveControlEvaluation {
        violated,
        compliant,
        abstained,
        sample_violated,
        sample_compliant,
        sample_abstained,
        observed_by_agent: agent,
        summary_reason_ko: reason_ko.to_string(),
    })
}

fn eval_from_findings(
    baseline_outcomes: &HashMap<String, BaselineRuleOutcome>,
    rule_ids: &[&str],
    agent: &'static str,
    reason_ko: &str,
) -> Option<LiveControlEvaluation> {
    let mut violated = 0i64;
    let mut compliant = 0i64;
    let mut abstained = 0i64;
    let mut sv = Vec::new();
    let mut sc = Vec::new();
    let mut sa = Vec::new();
    let mut matched_any = false;
    for rid in rule_ids {
        if let Some(o) = baseline_outcomes.get(*rid) {
            matched_any = true;
            violated += o.violated;
            compliant += o.compliant;
            abstained += o.abstained;
            for r in &o.sample_violated {
                if sv.len() < 12 && !sv.contains(r) {
                    sv.push(r.clone());
                }
            }
            for r in &o.sample_compliant {
                if sc.len() < 12 && !sc.contains(r) {
                    sc.push(r.clone());
                }
            }
            for r in &o.sample_abstained {
                if sa.len() < 8 && !sa.contains(r) {
                    sa.push(r.clone());
                }
            }
        }
    }
    if !matched_any || (violated == 0 && compliant == 0) {
        return None;
    }
    Some(LiveControlEvaluation {
        violated,
        compliant,
        abstained,
        sample_violated: sv,
        sample_compliant: sc,
        sample_abstained: sa,
        observed_by_agent: agent,
        summary_reason_ko: reason_ko.to_string(),
    })
}

fn merge_evals(evals: Vec<Option<LiveControlEvaluation>>, agent: &'static str, reason_ko: &str) -> Option<LiveControlEvaluation> {
    let mut violated = 0i64;
    let mut compliant = 0i64;
    let mut abstained = 0i64;
    let mut sv = Vec::new();
    let mut sc = Vec::new();
    let mut sa = Vec::new();
    let mut any = false;
    for ev in evals.into_iter().flatten() {
        any = true;
        violated += ev.violated;
        compliant += ev.compliant;
        abstained += ev.abstained;
        for r in ev.sample_violated {
            if sv.len() < 12 && !sv.contains(&r) {
                sv.push(r);
            }
        }
        for r in ev.sample_compliant {
            if sc.len() < 12 && !sc.contains(&r) {
                sc.push(r);
            }
        }
        for r in ev.sample_abstained {
            if sa.len() < 8 && !sa.contains(&r) {
                sa.push(r);
            }
        }
    }
    if !any || (violated == 0 && compliant == 0) {
        return None;
    }
    Some(LiveControlEvaluation {
        violated,
        compliant,
        abstained,
        sample_violated: sv,
        sample_compliant: sc,
        sample_abstained: sa,
        observed_by_agent: agent,
        summary_reason_ko: reason_ko.to_string(),
    })
}

fn port_spec_includes_risky(spec: &str) -> bool {
    const RISKY_PORTS: &[u16] = &[22, 3389, 5432, 1433, 3306, 6379];
    let trimmed = spec.trim();
    if trimmed == "*" {
        return true;
    }
    if let Some((start_s, end_s)) = trimmed.split_once('-') {
        if let (Ok(lo), Ok(hi)) = (start_s.trim().parse::<u16>(), end_s.trim().parse::<u16>()) {
            let (a, b) = if lo <= hi { (lo, hi) } else { (hi, lo) };
            return RISKY_PORTS.iter().any(|&rp| rp >= a && rp <= b);
        }
        return false;
    }
    if let Ok(port) = trimmed.parse::<u16>() {
        return RISKY_PORTS.contains(&port);
    }
    false
}

fn is_nsg_safe_from_open_mgmt(top: &Value, inner: &Value) -> Option<bool> {
    let rules = inner
        .get("securityRules")
        .and_then(Value::as_array)
        .or_else(|| top.get("inbound_security_rules").and_then(Value::as_array))
        .or_else(|| top.get("security_rules").and_then(Value::as_array))?;
    let is_open_src = |src: &str| {
        matches!(
            src.trim(),
            "*" | "Internet" | "internet" | "0.0.0.0/0" | "Any" | "any" | "::/0"
        )
    };
    for rule in rules {
        let props = rule.get("properties").unwrap_or(rule);
        let access = props.get("access").and_then(Value::as_str).unwrap_or("");
        let dir = props.get("direction").and_then(Value::as_str).unwrap_or("Inbound");
        if !access.eq_ignore_ascii_case("allow") || !dir.eq_ignore_ascii_case("inbound") {
            continue;
        }
        let src = props
            .get("sourceAddressPrefix")
            .and_then(Value::as_str)
            .unwrap_or("");
        let srcs_any = props
            .get("sourceAddressPrefixes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .any(is_open_src)
            })
            .unwrap_or(false);
        if !is_open_src(src) && !srcs_any {
            continue;
        }
        let dst_port = props
            .get("destinationPortRange")
            .and_then(Value::as_str)
            .unwrap_or("");
        let dst_ports = props
            .get("destinationPortRanges")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if port_spec_includes_risky(dst_port)
            || dst_ports.iter().any(|p| port_spec_includes_risky(p))
        {
            return Some(false);
        }
    }
    Some(true)
}

fn eval_storage_https_and_tls(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["object-storage"],
        "fdai.pantheon.tyr",
        "Storage Account HTTPS 전용 및 최소 TLS 1.2 실측 속성 평가",
        |_, top, inner| {
            let https = inner.get("supportsHttpsTrafficOnly").and_then(Value::as_bool);
            let tls = inner.get("minimumTlsVersion").and_then(Value::as_str);
            if https.is_none() && tls.is_none() {
                return None;
            }
            let tls_ok = tls
                .map(|t| t.eq_ignore_ascii_case("TLS1_2") || t.eq_ignore_ascii_case("TLS1_3"))
                .unwrap_or(true);
            let is_nfs_storage = inner
                .get("isNfsV3Enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || top
                    .get("kind")
                    .and_then(Value::as_str)
                    .map(|k| k.eq_ignore_ascii_case("FileStorage"))
                    .unwrap_or(false);
            if is_nfs_storage && https == Some(false) {
                // Azure ARM forbids supportsHttpsTrafficOnly=true on NFS FileStorage/NFSv3 accounts:
                // abstain rather than emit a false positive when TLS floor is compliant.
                return if tls_ok { None } else { Some(false) };
            }
            let https_ok = https.unwrap_or(true);
            Some(https_ok && tls_ok)
        },
    )
}

fn eval_function_https(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["compute.function"],
        "fdai.pantheon.tyr",
        "Azure Function App HTTPS 전용 설정 실측 평가",
        |_, _, inner| inner.get("httpsOnly").and_then(Value::as_bool),
    )
}

fn eval_storage_encryption(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["object-storage"],
        "fdai.pantheon.tyr",
        "Storage Account 저장 데이터 암호화 실측 속성 평가",
        |_, _, inner| {
            let enc = inner.get("encryption")?;
            let blob_ok = enc.pointer("/services/blob/enabled").and_then(Value::as_bool).unwrap_or(true);
            let key_src = enc.get("keySource").and_then(Value::as_str).unwrap_or("");
            Some(blob_ok && !key_src.is_empty())
        },
    )
}

fn eval_disk_encryption(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["disk"],
        "fdai.pantheon.tyr",
        "Managed Disk 저장 데이터 암호화 실측 속성 평가",
        |_, _, inner| {
            let enc_type = inner.pointer("/encryption/type").and_then(Value::as_str)?;
            Some(!enc_type.is_empty())
        },
    )
}

fn eval_disk_network_restricted(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["disk"],
        "fdai.pantheon.tyr",
        "Managed Disk 공용 네트워크 접근 차단 실측 평가",
        |_, _, inner| {
            if let Some(pna) = inner.get("publicNetworkAccess").and_then(Value::as_str) {
                return Some(pna.eq_ignore_ascii_case("Disabled"));
            }
            let nap = inner.get("networkAccessPolicy").and_then(Value::as_str)?;
            Some(!nap.eq_ignore_ascii_case("AllowAll"))
        },
    )
}

fn eval_storage_public_network(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["object-storage"],
        "fdai.pantheon.tyr",
        "Storage Account 공용 접근 차단 및 Private Endpoint 실측 평가",
        |_, _, inner| {
            let blob_pub = inner.get("allowBlobPublicAccess").and_then(Value::as_bool);
            let pna = inner.get("publicNetworkAccess").and_then(Value::as_str);
            let pe_cnt = inner
                .get("privateEndpointConnections")
                .and_then(Value::as_array)
                .map(|a| a.len())
                .unwrap_or(0);
            let acl_deny = inner
                .pointer("/networkAcls/defaultAction")
                .and_then(Value::as_str)
                .map(|a| a.eq_ignore_ascii_case("Deny"))
                .unwrap_or(false);
            if blob_pub.is_none() && pna.is_none() && pe_cnt == 0 && !acl_deny {
                return None;
            }
            let no_anon_blob = blob_pub.map(|b| !b).unwrap_or(true);
            let pna_disabled = pna.map(|p| p.eq_ignore_ascii_case("Disabled")).unwrap_or(false);
            let pna_explicit_enabled = pna.map(|p| p.eq_ignore_ascii_case("Enabled")).unwrap_or(false);
            // A Private Endpoint alone does NOT block public internet ingress when PublicNetworkAccess is
            // explicitly Enabled and networkAcls.defaultAction is Allow.
            let net_private = pna_disabled || acl_deny || (pe_cnt > 0 && !pna_explicit_enabled);
            Some(no_anon_blob && net_private)
        },
    )
}

fn eval_storage_redundancy(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["object-storage"],
        "fdai.pantheon.freyja",
        "Storage Account SKU 이중화(ZRS/GRS/GZRS vs LRS) 실측 평가",
        |_, top, _| {
            let sku = top.pointer("/sku/name").and_then(Value::as_str)?;
            let up = sku.to_ascii_uppercase();
            Some(up.contains("ZRS") || up.contains("GRS") || up.contains("GZRS"))
        },
    )
}

fn eval_kv_soft_delete(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["secret-store"],
        "fdai.pantheon.tyr",
        "Key Vault Soft Delete 활성화 실측 속성 평가",
        |_, _, inner| inner.get("enableSoftDelete").and_then(Value::as_bool),
    )
}

fn eval_kv_purge_protection(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["secret-store"],
        "fdai.pantheon.tyr",
        "Key Vault Purge Protection 활성화 실측 속성 평가",
        |_, _, inner| Some(inner.get("enablePurgeProtection").and_then(Value::as_bool).unwrap_or(false)),
    )
}

fn eval_kv_rbac(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["secret-store"],
        "fdai.pantheon.tyr",
        "Key Vault Azure RBAC 권한 모델 활성화 실측 평가",
        |_, _, inner| inner.get("enableRbacAuthorization").and_then(Value::as_bool),
    )
}

fn eval_kv_private_endpoint(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["secret-store"],
        "fdai.pantheon.tyr",
        "Key Vault Private Endpoint 및 공용 네트워크 차단 실측 평가",
        |_, _, inner| {
            let pna = inner.get("publicNetworkAccess").and_then(Value::as_str);
            let pe_cnt = inner
                .get("privateEndpointConnections")
                .and_then(Value::as_array)
                .map(|a| a.len())
                .unwrap_or(0);
            let acl_deny = inner
                .pointer("/networkAcls/defaultAction")
                .and_then(Value::as_str)
                .map(|a| a.eq_ignore_ascii_case("Deny"))
                .unwrap_or(false);
            let pna_disabled = pna.map(|p| p.eq_ignore_ascii_case("Disabled")).unwrap_or(false);
            let pna_explicit_enabled = pna.map(|p| p.eq_ignore_ascii_case("Enabled")).unwrap_or(false);
            Some(pna_disabled || acl_deny || (pe_cnt > 0 && !pna_explicit_enabled))
        },
    )
}

fn eval_pg_ha(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["postgresql-server"],
        "fdai.pantheon.freyja",
        "PostgreSQL Flexible Server 고가용성(HA) 모드 실측 평가",
        |_, _, inner| {
            let mode = inner.pointer("/highAvailability/mode").and_then(Value::as_str)?;
            Some(!mode.eq_ignore_ascii_case("Disabled") && !mode.is_empty())
        },
    )
}

fn eval_pg_backup(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["postgresql-server"],
        "fdai.pantheon.freyja",
        "PostgreSQL 자동 백업 보존 기간(7일 이상) 실측 평가",
        |_, _, inner| {
            let days = inner.pointer("/backup/backupRetentionDays").and_then(Value::as_i64)?;
            Some(days >= 7)
        },
    )
}

fn eval_pg_geo_backup(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["postgresql-server"],
        "fdai.pantheon.freyja",
        "PostgreSQL 지역 중복 백업(Geo-Redundant Backup) 실측 평가",
        |_, _, inner| {
            let geo = inner.pointer("/backup/geoRedundantBackup").and_then(Value::as_str)?;
            Some(geo.eq_ignore_ascii_case("Enabled"))
        },
    )
}

fn eval_pg_private_network(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["postgresql-server"],
        "fdai.pantheon.tyr",
        "PostgreSQL 공용 네트워크 접근 차단 실측 평가",
        |_, _, inner| {
            let pna = inner.pointer("/network/publicNetworkAccess").and_then(Value::as_str)?;
            Some(pna.eq_ignore_ascii_case("Disabled"))
        },
    )
}

fn eval_pg_entra_auth(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["postgresql-server"],
        "fdai.pantheon.tyr",
        "PostgreSQL Microsoft Entra ID 인증 활성화 실측 평가",
        |_, _, inner| {
            let ad = inner.pointer("/authConfig/activeDirectoryAuth").and_then(Value::as_str)?;
            Some(ad.eq_ignore_ascii_case("Enabled"))
        },
    )
}

fn eval_aks_availability_zones(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["kubernetes-node-pool"],
        "fdai.pantheon.freyja",
        "AKS 노드 풀 가용성 영역(2개 이상 AZ) 분산 배치 실측 평가",
        |_, top, inner| {
            let zones = inner
                .get("availabilityZones")
                .and_then(Value::as_array)
                .or_else(|| top.get("availability_zones").and_then(Value::as_array));
            Some(zones.map(|z| z.len() >= 2).unwrap_or(false))
        },
    )
}

fn eval_aks_autoscaling(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["kubernetes-node-pool"],
        "fdai.pantheon.freyja",
        "AKS 노드 풀 클러스터 자동 확장(Autoscaler) 실측 평가",
        |_, _, inner| Some(inner.get("enableAutoScaling").and_then(Value::as_bool).unwrap_or(false)),
    )
}

fn eval_aks_nodepool_count(
    onto_index: &GovernanceOntologyIndex,
    pool_mode: Option<&str>,
) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["kubernetes-node-pool"],
        "fdai.pantheon.freyja",
        "AKS 노드 풀 최소 노드 수(2대 이상 이중화) 실측 평가",
        |_, _, inner| {
            if let Some(wanted) = pool_mode {
                let mode = inner.get("mode").and_then(Value::as_str)?;
                if !mode.eq_ignore_ascii_case(wanted) {
                    return None;
                }
            }
            let cnt = inner.get("count").and_then(Value::as_i64);
            let min_cnt = inner.get("minCount").and_then(Value::as_i64);
            if cnt.is_none() && min_cnt.is_none() {
                return None;
            }
            Some(cnt.unwrap_or(0) >= 2 || min_cnt.unwrap_or(0) >= 2)
        },
    )
}

fn eval_aks_no_public_ip(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["kubernetes-node-pool"],
        "fdai.pantheon.tyr",
        "AKS 노드 공용 IP 비활성화 실측 평가",
        |_, _, inner| Some(!inner.get("enableNodePublicIP").and_then(Value::as_bool).unwrap_or(false)),
    )
}

fn eval_aks_host_encryption(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["kubernetes-node-pool"],
        "fdai.pantheon.tyr",
        "AKS 노드 호스트 암호화(Encryption at Host) 실측 평가",
        |_, _, inner| Some(inner.get("enableEncryptionAtHost").and_then(Value::as_bool).unwrap_or(false)),
    )
}

fn eval_aks_ephemeral_os_disk(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["kubernetes-node-pool"],
        "fdai.pantheon.freyja",
        "AKS 노드 임시 OS 디스크(Ephemeral) 사용 실측 평가",
        |_, _, inner| {
            let dtype = inner.get("osDiskType").and_then(Value::as_str)?;
            Some(dtype.eq_ignore_ascii_case("Ephemeral"))
        },
    )
}

fn eval_acr_anonymous_pull(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["container-registry"],
        "fdai.pantheon.tyr",
        "Container Registry 익명 Pull 비활성화 실측 평가",
        |_, _, inner| Some(!inner.get("anonymousPullEnabled").and_then(Value::as_bool).unwrap_or(false)),
    )
}

fn eval_acr_admin_user(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["container-registry"],
        "fdai.pantheon.tyr",
        "Container Registry 관리자 계정(Admin User) 비활성화 실측 평가",
        |_, _, inner| Some(!inner.get("adminUserEnabled").and_then(Value::as_bool).unwrap_or(false)),
    )
}

fn eval_acr_zone_redundancy(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["container-registry"],
        "fdai.pantheon.freyja",
        "Container Registry 가용성 영역 중복(Zone Redundancy) 실측 평가",
        |_, _, inner| {
            let zr = inner.get("zoneRedundancy").and_then(Value::as_str)?;
            Some(zr.eq_ignore_ascii_case("Enabled"))
        },
    )
}

fn eval_acr_private_network(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["container-registry"],
        "fdai.pantheon.tyr",
        "Container Registry 공용 접근 차단 및 Private Endpoint 실측 평가",
        |_, _, inner| {
            let pna = inner.get("publicNetworkAccess").and_then(Value::as_str);
            let pe_cnt = inner
                .get("privateEndpointConnections")
                .and_then(Value::as_array)
                .map(|a| a.len())
                .unwrap_or(0);
            Some(pe_cnt > 0 || pna.map(|p| p.eq_ignore_ascii_case("Disabled")).unwrap_or(false))
        },
    )
}

fn eval_nsg_perimeter(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["network.nsg"],
        "fdai.pantheon.tyr",
        "NSG 인바운드 관리 포트(SSH/RDP/DB/*) 외부 개방 여부 실측 평가",
        |_, top, inner| is_nsg_safe_from_open_mgmt(top, inner),
    )
}

fn eval_vnet_ddos(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["network.vnet"],
        "fdai.pantheon.tyr",
        "Virtual Network DDoS Protection 활성화 실측 평가",
        |_, _, inner| Some(inner.get("enableDdosProtection").and_then(Value::as_bool).unwrap_or(false)),
    )
}

fn eval_lb_standard_sku(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["network.load-balancer"],
        "fdai.pantheon.freyja",
        "Load Balancer Standard SKU 사용 실측 평가",
        |_, top, _| {
            let sku = top.pointer("/sku/name").and_then(Value::as_str)?;
            Some(sku.eq_ignore_ascii_case("Standard") || sku.eq_ignore_ascii_case("Gateway"))
        },
    )
}

fn eval_lb_health_probes(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["network.load-balancer"],
        "fdai.pantheon.freyja",
        "Load Balancer 상태 프로브(Health Probe) 구성 실측 평가",
        |_, _, inner| {
            let probes = inner.get("probes").and_then(Value::as_array)?;
            Some(!probes.is_empty())
        },
    )
}

fn eval_pip_standard_sku(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["network.public-ip"],
        "fdai.pantheon.freyja",
        "Public IP Standard SKU 사용 실측 평가",
        |_, top, _| {
            let sku = top.pointer("/sku/name").and_then(Value::as_str)?;
            Some(sku.eq_ignore_ascii_case("Standard"))
        },
    )
}

fn eval_vm_boot_diagnostics(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["compute.vm"],
        "fdai.pantheon.freyja",
        "VM 부팅 진단(Boot Diagnostics) 활성화 실측 평가",
        |_, _, inner| {
            Some(
                inner
                    .pointer("/diagnosticsProfile/bootDiagnostics/enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            )
        },
    )
}

fn eval_vm_trusted_launch(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["compute.vm"],
        "fdai.pantheon.tyr",
        "VM Trusted Launch / Confidential 보안 프로필 실측 평가",
        |_, _, inner| {
            let st = inner
                .pointer("/securityProfile/securityType")
                .and_then(Value::as_str)
                .unwrap_or("");
            Some(st.eq_ignore_ascii_case("TrustedLaunch") || st.eq_ignore_ascii_case("ConfidentialVM"))
        },
    )
}

fn eval_log_workspace_retention(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["log-workspace"],
        "fdai.pantheon.forseti",
        "Log Analytics 작업 영역 중앙 로그 수집 및 보존 기간(30일 이상) 실측 평가",
        |_, _, inner| {
            let days = inner.get("retentionInDays").and_then(Value::as_i64)?;
            Some(days >= 30)
        },
    )
}

fn eval_action_groups_present(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    let groups = resources_of_type(onto_index, &["action-group"]);
    if groups.is_empty() {
        return None;
    }
    Some(LiveControlEvaluation {
        violated: 0,
        compliant: groups.len() as i64,
        abstained: 0,
        sample_violated: Vec::new(),
        sample_compliant: groups.iter().take(12).map(|(_, r)| r.id.clone()).collect(),
        sample_abstained: Vec::new(),
        observed_by_agent: "fdai.pantheon.forseti",
        summary_reason_ko: "Azure Monitor Action Group 알림 수신 경로 구성 실측 확인".to_string(),
    })
}

fn eval_inventory_presence(onto_index: &GovernanceOntologyIndex, rt_needles: &[&str], agent: &'static str, reason_ko: &str) -> Option<LiveControlEvaluation> {
    let found = resources_of_type(onto_index, rt_needles);
    if found.is_empty() {
        return None;
    }
    Some(LiveControlEvaluation {
        violated: 0,
        compliant: found.len() as i64,
        abstained: 0,
        sample_violated: Vec::new(),
        sample_compliant: found.iter().take(12).map(|(_, r)| r.id.clone()).collect(),
        sample_abstained: Vec::new(),
        observed_by_agent: agent,
        summary_reason_ko: reason_ko.to_string(),
    })
}

fn eval_container_app_replicas(onto_index: &GovernanceOntologyIndex) -> Option<LiveControlEvaluation> {
    eval_predicate_over_resources(
        onto_index,
        &["compute.container-app"],
        "fdai.pantheon.freyja",
        "Container App 최소 레플리카(2개 이상) 및 인그레스 보안 실측 평가",
        |_, _, inner| {
            let min_rep = inner.pointer("/template/scale/minReplicas").and_then(Value::as_i64)?;
            Some(min_rep >= 2)
        },
    )
}

fn eval_shield_aggregate(
    shield_outcomes: &HashMap<String, SubscriptionShieldLiveRuleOutcome>,
    reason_ko: &str,
) -> Option<LiveControlEvaluation> {
    let mut violated = 0i64;
    let mut compliant = 0i64;
    let mut sv = Vec::new();
    let mut any = false;
    for so in shield_outcomes.values() {
        if so.evaluated {
            any = true;
            violated += i64::try_from(so.violated).unwrap_or(0);
            compliant += i64::try_from(so.compliant).unwrap_or(0);
            for r in &so.sample_violated_resources {
                if sv.len() < 12 && !sv.contains(r) {
                    sv.push(r.clone());
                }
            }
        }
    }
    if !any || (violated == 0 && compliant == 0) {
        return None;
    }
    Some(LiveControlEvaluation {
        violated,
        compliant,
        abstained: 0,
        sample_violated: sv,
        sample_compliant: Vec::new(),
        sample_abstained: Vec::new(),
        observed_by_agent: "fdai.pantheon.tyr",
        summary_reason_ko: reason_ko.to_string(),
    })
}

fn evaluate_mcsb_control(
    cid: &str,
    onto_index: &GovernanceOntologyIndex,
    baseline_outcomes: &HashMap<String, BaselineRuleOutcome>,
    shield_outcomes: &HashMap<String, SubscriptionShieldLiveRuleOutcome>,
) -> Option<LiveControlEvaluation> {
    match cid {
        "am-1" => eval_inventory_presence(
            onto_index,
            &["subscription", "resource-group"],
            "fdai.pantheon.huginn",
            "구독·리소스 그룹 실시간 온톨로지 자산 인벤토리 수집 확인",
        ),
        "br-1" => eval_pg_backup(onto_index),
        "dp-3" => merge_evals(
            vec![eval_storage_https_and_tls(onto_index), eval_function_https(onto_index)],
            "fdai.pantheon.tyr",
            "전송 중 데이터 암호화(Storage HTTPS/TLS 1.2 · Function HTTPS) 실측 평가",
        ),
        "dp-4" => merge_evals(
            vec![
                eval_storage_encryption(onto_index),
                eval_disk_encryption(onto_index),
                eval_aks_host_encryption(onto_index),
            ],
            "fdai.pantheon.tyr",
            "저장 데이터 기본 암호화(Storage · Disk · AKS Host) 실측 평가",
        ),
        "dp-8" => merge_evals(
            vec![eval_kv_soft_delete(onto_index), eval_kv_purge_protection(onto_index)],
            "fdai.pantheon.tyr",
            "Key Vault Soft Delete · Purge Protection 실측 평가",
        ),
        "im-1" => merge_evals(
            vec![eval_pg_entra_auth(onto_index), eval_acr_admin_user(onto_index)],
            "fdai.pantheon.tyr",
            "중앙 ID(Entra ID) 인증 및 로컬 관리자 계정 비활성화 실측 평가",
        ),
        "im-3" => eval_from_findings(
            baseline_outcomes,
            &["compute.vm.managed-identity.assigned"],
            "fdai.pantheon.tyr",
            "VM 관리 ID(Managed Identity) 할당 실측 평가",
        ),
        "lt-3" => eval_from_findings(
            baseline_outcomes,
            &[
                "secret-store.diagnostic-settings-required",
                "object-storage.diagnostic-settings-required",
                "postgresql-server.diagnostic-settings-required",
            ],
            "fdai.pantheon.forseti",
            "진단 로그 설정 실측 평가",
        ),
        "lt-6" => eval_log_workspace_retention(onto_index),
        "ns-1" => eval_nsg_perimeter(onto_index),
        "ns-2" => merge_evals(
            vec![
                eval_storage_public_network(onto_index),
                eval_kv_private_endpoint(onto_index),
                eval_pg_private_network(onto_index),
                eval_acr_private_network(onto_index),
                eval_disk_network_restricted(onto_index),
                eval_aks_no_public_ip(onto_index),
            ],
            "fdai.pantheon.tyr",
            "PaaS/스토리지/DB/KV/ACR/디스크 공용 네트워크 차단 및 Private Endpoint 실측 평가",
        ),
        "ns-5" => eval_vnet_ddos(onto_index),
        "pa-7" => merge_evals(
            vec![eval_kv_rbac(onto_index), eval_acr_admin_user(onto_index)],
            "fdai.pantheon.tyr",
            "최소 권한(Key Vault RBAC · ACR 관리자 비활성화) 실측 평가",
        ),
        "pv-2" => eval_shield_aggregate(
            shield_outcomes,
            "구독 보안 가드 및 MCSB 기준선 실시간 평가 결과 집계",
        ),
        _ => None,
    }
}

fn evaluate_caf_control(
    cid: &str,
    onto_index: &GovernanceOntologyIndex,
    baseline_outcomes: &HashMap<String, BaselineRuleOutcome>,
    shield_outcomes: &HashMap<String, SubscriptionShieldLiveRuleOutcome>,
) -> Option<LiveControlEvaluation> {
    match cid {
        "govern" | "landing-zone.governance" | "landing-zone.security" => merge_evals(
            vec![
                eval_shield_aggregate(shield_outcomes, "구독 보안 가드 실측 집계"),
                eval_nsg_perimeter(onto_index),
                eval_storage_https_and_tls(onto_index),
            ],
            "fdai.pantheon.tyr",
            "구독 보안 기준선·NSG·암호화 정책 거버넌스 실측 평가",
        ),
        "secure" | "landing-zone.network-connectivity" => merge_evals(
            vec![
                eval_nsg_perimeter(onto_index),
                eval_storage_public_network(onto_index),
                eval_kv_private_endpoint(onto_index),
            ],
            "fdai.pantheon.tyr",
            "네트워크 경계(NSG) 및 Private Endpoint 구성 실측 평가",
        ),
        "landing-zone.identity-access" => merge_evals(
            vec![
                eval_from_findings(
                    baseline_outcomes,
                    &["compute.vm.managed-identity.assigned"],
                    "fdai.pantheon.tyr",
                    "VM 관리 ID 실측 평가",
                ),
                eval_kv_rbac(onto_index),
            ],
            "fdai.pantheon.tyr",
            "Entra RBAC 및 관리 ID 접근 제어 실측 평가",
        ),
        "landing-zone.resource-organization" => eval_from_findings(
            baseline_outcomes,
            &[
                "resource-group.environment-tag.required",
                "resource-group.owner-tag.required",
                "resource-group.cost-center-tag.required",
                "compute.vm.environment-tag.required",
            ],
            "fdai.pantheon.forseti",
            "리소스 그룹·VM 필수 태그 및 계층 조직 실측 평가",
        ),
        "manage" | "landing-zone.management" => merge_evals(
            vec![
                eval_log_workspace_retention(onto_index),
                eval_action_groups_present(onto_index),
                eval_vm_boot_diagnostics(onto_index),
            ],
            "fdai.pantheon.forseti",
            "Log Analytics·Action Group·진단 모니터링 체계 실측 평가",
        ),
        _ => None,
    }
}

fn evaluate_architecture_control(
    fw: &str,
    cid: &str,
    onto_index: &GovernanceOntologyIndex,
    baseline_outcomes: &HashMap<String, BaselineRuleOutcome>,
) -> Option<LiveControlEvaluation> {
    if fw == "golive" {
        match cid {
            "golive:04" => {
                return merge_evals(
                    vec![
                        eval_aks_availability_zones(onto_index),
                        eval_aks_autoscaling(onto_index),
                        eval_aks_nodepool_count(onto_index, None),
                    ],
                    "fdai.pantheon.freyja",
                    "AKS 노드 풀 가용성 영역·자동 확장·이중화 노드 수 실측 평가",
                );
            }
            "golive:05" => {
                return merge_evals(
                    vec![
                        eval_aks_no_public_ip(onto_index),
                        eval_aks_host_encryption(onto_index),
                    ],
                    "fdai.pantheon.tyr",
                    "AKS 노드 공용 IP 차단 및 호스트 암호화 보안 실측 평가",
                );
            }
            "golive:45" => return eval_function_https(onto_index),
            _ => {}
        }
    }
    if fw == "waf" {
        match cid {
            "se:05" => {
                return merge_evals(
                    vec![
                        eval_kv_rbac(onto_index),
                        eval_pg_entra_auth(onto_index),
                        eval_from_findings(
                            baseline_outcomes,
                            &["compute.vm.managed-identity.assigned"],
                            "fdai.pantheon.tyr",
                            "VM 관리 ID 할당 실측 평가",
                        ),
                    ],
                    "fdai.pantheon.tyr",
                    "ID·접근 관리(RBAC·Entra·Managed Identity) 실측 평가",
                );
            }
            "se:06" => {
                return merge_evals(
                    vec![
                        eval_nsg_perimeter(onto_index),
                        eval_storage_public_network(onto_index),
                        eval_kv_private_endpoint(onto_index),
                    ],
                    "fdai.pantheon.tyr",
                    "네트워크 세그멘테이션(NSG · Private Endpoint) 실측 평가",
                );
            }
            "se:07" => {
                return merge_evals(
                    vec![
                        eval_storage_https_and_tls(onto_index),
                        eval_storage_encryption(onto_index),
                        eval_kv_purge_protection(onto_index),
                    ],
                    "fdai.pantheon.tyr",
                    "데이터 암호화 및 키 보호 실측 평가",
                );
            }
            "re:05" => {
                return merge_evals(
                    vec![
                        eval_aks_availability_zones(onto_index),
                        eval_pg_ha(onto_index),
                        eval_storage_redundancy(onto_index),
                        eval_acr_zone_redundancy(onto_index),
                    ],
                    "fdai.pantheon.freyja",
                    "핵심 리소스 이중화(AKS AZ · PostgreSQL HA · Storage/ACR Redundancy) 실측 평가",
                );
            }
            "oe:07" => {
                return merge_evals(
                    vec![
                        eval_log_workspace_retention(onto_index),
                        eval_action_groups_present(onto_index),
                    ],
                    "fdai.pantheon.forseti",
                    "모니터링·로그·알림 관측성 구성 실측 평가",
                );
            }
            _ => {}
        }
    }
    None
}

/// Runs the one live check that measures exactly what the control asks. A control that no check
/// answers stays not evaluated.
fn evaluate_resource_property_check(
    area: &str,
    title: &str,
    onto_index: &GovernanceOntologyIndex,
    baseline_outcomes: &HashMap<String, BaselineRuleOutcome>,
) -> Option<LiveControlEvaluation> {
    match select_property_check(area, title)? {
        PropertyCheck::KeyVaultPrivateNetwork => eval_kv_private_endpoint(onto_index),
        PropertyCheck::KeyVaultPurgeProtection => eval_kv_purge_protection(onto_index),
        PropertyCheck::KeyVaultSoftDelete => eval_kv_soft_delete(onto_index),
        PropertyCheck::KeyVaultRbac => eval_kv_rbac(onto_index),
        PropertyCheck::KeyVaultDiagnostics => eval_from_findings(
            baseline_outcomes,
            &["secret-store.diagnostic-settings-required"],
            "fdai.pantheon.forseti",
            "Key Vault 진단 로그 설정 실측 평가",
        ),
        PropertyCheck::RegistryAnonymousPull => eval_acr_anonymous_pull(onto_index),
        PropertyCheck::RegistryZoneRedundancy => eval_acr_zone_redundancy(onto_index),
        PropertyCheck::RegistryAdminUser => eval_acr_admin_user(onto_index),
        PropertyCheck::RegistryPrivateNetwork => eval_acr_private_network(onto_index),
        PropertyCheck::AksAvailabilityZones => eval_aks_availability_zones(onto_index),
        PropertyCheck::AksAutoscaling => eval_aks_autoscaling(onto_index),
        PropertyCheck::AksSystemPoolCount => eval_aks_nodepool_count(onto_index, Some("System")),
        PropertyCheck::AksUserPoolCount => eval_aks_nodepool_count(onto_index, Some("User")),
        PropertyCheck::AksNoPublicIp => eval_aks_no_public_ip(onto_index),
        PropertyCheck::AksEphemeralOsDisk => eval_aks_ephemeral_os_disk(onto_index),
        PropertyCheck::AksHostEncryption => eval_aks_host_encryption(onto_index),
        PropertyCheck::PostgresHighAvailability => eval_pg_ha(onto_index),
        PropertyCheck::PostgresGeoBackup => eval_pg_geo_backup(onto_index),
        PropertyCheck::PostgresBackupRetention => eval_pg_backup(onto_index),
        PropertyCheck::PostgresPrivateNetwork => eval_pg_private_network(onto_index),
        PropertyCheck::PostgresEntraAuth => eval_pg_entra_auth(onto_index),
        PropertyCheck::StorageHttpsAndTls => eval_storage_https_and_tls(onto_index),
        PropertyCheck::StoragePublicNetwork => eval_storage_public_network(onto_index),
        PropertyCheck::StorageRedundancy => eval_storage_redundancy(onto_index),
        PropertyCheck::StorageEncryption => eval_storage_encryption(onto_index),
        PropertyCheck::LoadBalancerStandardSku => eval_lb_standard_sku(onto_index),
        PropertyCheck::LoadBalancerHealthProbe => eval_lb_health_probes(onto_index),
        PropertyCheck::PublicIpStandardSku => eval_pip_standard_sku(onto_index),
        PropertyCheck::VnetDdosProtection => eval_vnet_ddos(onto_index),
        PropertyCheck::NsgManagementPorts => eval_nsg_perimeter(onto_index),
        PropertyCheck::VmBootDiagnostics => eval_vm_boot_diagnostics(onto_index),
        PropertyCheck::VmTrustedLaunch => eval_vm_trusted_launch(onto_index),
        PropertyCheck::DiskNetworkAccess => eval_disk_network_restricted(onto_index),
        PropertyCheck::ContainerAppReplicas => eval_container_app_replicas(onto_index),
        PropertyCheck::FunctionHttpsOnly => eval_function_https(onto_index),
        PropertyCheck::LogWorkspaceRetention => eval_log_workspace_retention(onto_index),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::governance::catalog_documents::ObservedOntologyResource;
    use serde_json::json;

    fn make_index(items: Vec<(&str, &str, Value)>) -> GovernanceOntologyIndex {
        let mut resources = Vec::new();
        let mut by_id = HashMap::new();
        let mut canon_masks = Vec::new();
        let mut live_props = HashMap::new();
        for (i, (id, rt, props)) in items.into_iter().enumerate() {
            let rt_low = rt.to_ascii_lowercase();
            by_id.insert(id.to_string(), i);
            canon_masks.push(compute_resource_canon_mask(&rt_low));
            live_props.insert(i, props);
            resources.push(ObservedOntologyResource {
                id: id.to_string(),
                name: id.to_string(),
                resource_type: rt.to_string(),
                resource_type_low: rt_low,
                resource_group: "rg-test".to_string(),
                subscription_id: "sub-test".to_string(),
            });
        }
        GovernanceOntologyIndex {
            resources,
            by_id,
            canon_masks,
            live_props,
            latest_updated_secs: 1_796_000_000,
            db_measured: true,
        }
    }

    #[test]
    fn canonical_hints_ignore_non_resource_rule_ids_for_caf_and_mcsb() {
        let caf_hints = extract_canonical_resource_hints(
            &["adoption-delivery-procedure".to_string(), "OE:04".to_string()],
            "methodology",
            "Adopt",
            "",
        );
        assert!(caf_hints.is_empty(), "expected empty hints, got {caf_hints:?}");

        let mcsb_hints = extract_canonical_resource_hints(
            &["mcsb-am-1-control-evidence".to_string()],
            "am",
            "Track asset inventory and their risks",
            "",
        );
        assert!(mcsb_hints.is_empty(), "expected empty hints, got {mcsb_hints:?}");

        let alz_hints = extract_canonical_resource_hints(
            &["CAF:ready".to_string(), "WAF:SE:01".to_string()],
            "About your organization",
            "What is your organization's current operating model?",
            "",
        );
        assert!(alz_hints.is_empty(), "expected empty hints, got {alz_hints:?}");
    }

    #[test]
    fn service_scope_matches_kubernetes_node_pool_and_excludes_absent_services() {
        let idx = make_index(vec![("np-1", "kubernetes-node-pool", json!({}))]);
        assert_eq!(
            service_types_match_inventory(
                &["microsoft.containerservice/managedclusters".to_string()],
                &idx,
            ),
            Some(true)
        );
        assert_eq!(
            service_types_match_inventory(&["microsoft.apimanagement/service".to_string()], &idx),
            Some(false)
        );
    }

    #[test]
    fn live_evaluator_measures_real_arm_properties_honestly() {
        let idx = make_index(vec![
            (
                "st-ok",
                "object-storage",
                json!({
                    "sku": { "name": "Standard_ZRS" },
                    "properties": {
                        "supportsHttpsTrafficOnly": true,
                        "minimumTlsVersion": "TLS1_2",
                        "allowBlobPublicAccess": false,
                        "publicNetworkAccess": "Disabled"
                    }
                }),
            ),
            (
                "kv-1",
                "secret-store",
                json!({
                    "properties": {
                        "enableSoftDelete": true,
                        "enablePurgeProtection": false,
                        "privateEndpointConnections": []
                    }
                }),
            ),
        ]);
        let empty_bo = HashMap::new();
        let empty_so = HashMap::new();

        let dp3 = evaluate_framework_control_live(&LiveEvalContext {
            framework_key: "mcsb",
            control_id: "DP-3",
            title: "Encrypt sensitive data in transit",
            area: "dp",
            onto_index: &idx,
            baseline_outcomes: &empty_bo,
            shield_outcomes: &empty_so,
        })
        .expect("DP-3 should evaluate against live storage account");
        assert_eq!(dp3.compliant, 1);
        assert_eq!(dp3.violated, 0);

        let kv_pe = evaluate_framework_control_live(&LiveEvalContext {
            framework_key: "wara",
            control_id: "00c3d2b0",
            title: "Private endpoint should be configured for Key Vault",
            area: "Medium",
            onto_index: &idx,
            baseline_outcomes: &empty_bo,
            shield_outcomes: &empty_so,
        })
        .expect("Key Vault private endpoint should evaluate against live key vault");
        assert_eq!(kv_pe.violated, 1);
        assert_eq!(kv_pe.compliant, 0);

        // Organizational control with no technical evidence MUST return None (never fake compliant)
        let strat = evaluate_framework_control_live(&LiveEvalContext {
            framework_key: "caf",
            control_id: "strategy",
            title: "Strategy",
            area: "methodology",
            onto_index: &idx,
            baseline_outcomes: &empty_bo,
            shield_outcomes: &empty_so,
        });
        assert!(strat.is_none());
    }

    fn evaluate(
        idx: &GovernanceOntologyIndex,
        framework_key: &str,
        control_id: &str,
        area: &str,
        title: &str,
    ) -> Option<LiveControlEvaluation> {
        evaluate_framework_control_live(&LiveEvalContext {
            framework_key,
            control_id,
            title,
            area,
            onto_index: idx,
            baseline_outcomes: &HashMap::new(),
            shield_outcomes: &HashMap::new(),
        })
    }

    #[test]
    fn a_control_is_never_judged_by_a_check_on_another_service_or_property() {
        let idx = make_index(vec![
            ("acr-1", "container-registry", json!({ "properties": { "zoneRedundancy": "Disabled" } })),
            ("vnet-1", "network.vnet", json!({ "properties": { "enableDdosProtection": false } })),
            ("ag-1", "action-group", json!({ "properties": {} })),
            ("nsg-1", "network.nsg", json!({ "properties": { "securityRules": [] } })),
            (
                "pip-1",
                "network.public-ip",
                json!({ "sku": { "name": "Standard" }, "properties": {} }),
            ),
        ]);
        for (framework, id, area, title) in [
            // "across" used to read as "acr", so the registry's zone setting failed these.
            ("wara", "2bd0be95", "azure-resources.compute.virtualmachines", "Deploy VMs across Availability Zones"),
            ("wara", "c72b7fee", "azure-resources.network.azurefirewalls", "Deploy Azure Firewall across multiple availability zones"),
            ("mission-critical", "MC:02", "Reliability", "Have you distributed the application globally across multiple Azure regions and availability zones?"),
            // The open-port check does not answer diagnostics, locks or change monitoring.
            ("wara", "d2976d3e", "azure-resources.network.networksecuritygroups", "Configure Diagnostic Settings for all network security groups"),
            ("wara", "52ac35e8", "azure-resources.network.networksecuritygroups", "Configure locks for Network Security Groups to avoid accidental changes and/or deletion"),
            // There is no VPN gateway: the public IP SKU says nothing about it.
            ("wara", "5b1933a6", "azure-resources.network.virtualnetworkgateways", "Deploy VPN gateways with zone-redundant Public IPs"),
            // A web application firewall is not DDoS protection, and an action group is not a log store.
            ("mcsb", "NS-6", "NS", "Deploy web application firewall"),
            ("mcsb", "LT-5", "LT", "Centralize security log management and analysis"),
            ("mcsb", "GS-1", "GS", "Align organization roles, responsibilities and accountabilities"),
        ] {
            assert!(evaluate(&idx, framework, id, area, title).is_none(), "{id} {title}");
        }
        let ddos = evaluate(&idx, "mcsb", "NS-5", "NS", "Deploy DDOS protection")
            .expect("NS-5 reads the VNet DDoS setting");
        assert_eq!((ddos.violated, ddos.compliant), (1, 0));
        let registry = evaluate(
            &idx,
            "wara",
            "63491f70",
            "azure-resources.containerregistry.registries",
            "Enable zone redundancy",
        )
        .expect("the registry control reads the registry");
        assert_eq!(registry.sample_violated, vec!["acr-1".to_string()]);
    }

    #[test]
    fn resource_types_match_exactly_when_a_check_collects_its_targets() {
        let idx = make_index(vec![
            ("vm-1", "compute.vm", json!({})),
            ("ext-1", "compute.vm-extension", json!({})),
            ("snap-1", "disk-snapshot", json!({})),
        ]);
        let ids = |types: &[&str]| -> Vec<String> {
            resources_of_type(&idx, types).into_iter().map(|(_, r)| r.id.clone()).collect()
        };
        assert_eq!(ids(&["compute.vm"]), vec!["vm-1".to_string()]);
        assert!(ids(&["disk"]).is_empty());
        assert!(!is_same_service_type("compute.vm-extension", "vm"));
        assert!(is_same_service_type("compute.vm", "vm"));
    }

    #[test]
    fn live_evaluator_prevents_nsg_nfs_and_public_access_false_positives_and_negatives() {
        // 1) NSG: port 5222 / 8220 must NOT false-positive on "22"; range 20-25 and sourceAddressPrefixes MUST be caught.
        let nsg_safe = json!({
            "securityRules": [
                { "properties": { "access": "Allow", "direction": "Inbound", "sourceAddressPrefix": "Internet", "destinationPortRange": "5222" } },
                { "properties": { "access": "Allow", "direction": "Inbound", "sourceAddressPrefix": "*", "destinationPortRanges": ["8220", "13389"] } }
            ]
        });
        assert_eq!(is_nsg_safe_from_open_mgmt(&json!({}), &nsg_safe), Some(true));

        let nsg_range_vuln = json!({
            "securityRules": [
                { "properties": { "access": "Allow", "direction": "Inbound", "sourceAddressPrefixes": ["10.0.0.0/8", "0.0.0.0/0"], "destinationPortRange": "20-25" } }
            ]
        });
        assert_eq!(is_nsg_safe_from_open_mgmt(&json!({}), &nsg_range_vuln), Some(false));

        // 2) NFS FileStorage account with httpsOnly=false + TLS1_2 must abstain (not false-positive fail).
        let nfs_idx = make_index(vec![
            (
                "stfdaipgnfsddcc51",
                "object-storage",
                json!({
                    "kind": "FileStorage",
                    "properties": {
                        "supportsHttpsTrafficOnly": false,
                        "minimumTlsVersion": "TLS1_2",
                        "allowBlobPublicAccess": false,
                        "publicNetworkAccess": "Enabled",
                        "privateEndpointConnections": [{ "id": "pe-1" }],
                        "networkAcls": { "defaultAction": "Allow" }
                    }
                }),
            ),
        ]);
        // HTTPS-only abstains on NFS FileStorage when TLS1_2 is met
        let https_eval = eval_storage_https_and_tls(&nfs_idx);
        assert!(https_eval.is_none(), "NFS FileStorage should abstain instead of false-positive violation");

        // 3) PublicNetworkAccess=Enabled + defaultAction=Allow + PE must STILL be flagged (no false negative).
        let pub_eval = eval_storage_public_network(&nfs_idx).expect("public network check should evaluate");
        assert_eq!(pub_eval.violated, 1);
        assert_eq!(pub_eval.compliant, 0);
    }
}
