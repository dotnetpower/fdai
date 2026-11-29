//! Native Pure-Rust FDAI Operating Ontology Metamodel, Catalog Validator, Release Builder,
//! Mermaid Renderer, Bounded Causal Topology Verifier, and Function Registry.
//!
//! Zero-I/O, zero `unsafe`, zero panics (`unwrap`/`expect`/`panic` denied).
//! Enforces FDAI Constitution Principles 2 (Ontology-grounded), 3 (Relationship/Time-aware),
//! 4 (Deterministic-first), and 6 (Evidence-governed): ontology declarations validate meaning
//! and never grant execution authority.

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const MAX_CAUSAL_VISITED: usize = 1_000;
pub const MAX_CAUSAL_DEPTH: usize = 4;

const ALLOWED_PROP_TYPES: &[&str] = &[
    "string", "integer", "number", "boolean", "object", "array", "datetime",
];
const ALLOWED_ACCESS_SCOPES: &[&str] = &["reader", "contributor", "approver", "owner"];
const ALLOWED_CARDINALITIES: &[&str] = &[
    "one_to_one",
    "one_to_many",
    "many_to_one",
    "many_to_many",
];
const ALLOWED_SEMANTIC_TRAITS: &[&str] = &[
    "attachment",
    "authorization",
    "classification",
    "composition",
    "connectivity",
    "containment",
    "dependency",
    "evidence",
    "ownership",
    "reciprocal",
    "taxonomy",
    "traffic",
];
const ALLOWED_FUNCTION_KINDS: &[&str] = &["query", "derive", "validate", "plan"];
const ALLOWED_ACTION_OPERATIONS: &[&str] = &[
    "create",
    "update",
    "delete",
    "disable",
    "enable",
    "tag",
    "drop",
    "purge",
    "scale",
    "restart",
    "failover",
    "rotate",
    "revert",
    "attach",
    "detach",
    "quarantine",
];
const ALLOWED_ROLLBACK_CONTRACTS: &[&str] = &[
    "pr_revert",
    "scripted",
    "pitr",
    "snapshot_restore",
    "state_forward_only",
];
const ALLOWED_ACTION_MODES: &[&str] = &["shadow", "enforce"];
const ALLOWED_CAUSAL_POLARITIES: &[&str] = &["excitatory", "inhibitory", "homeostatic"];
const ALLOWED_MECHANISM_KINDS: &[&str] = &[
    "linear",
    "piecewise_saturation",
    "queueing_kingman",
    "threshold_breaker",
];
const ALLOWED_TS_AGGREGATIONS: &[&str] = &["gauge", "counter", "histogram", "quantile", "event_rate"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PropertyDecl {
    pub prop_type: String,
    pub required: bool,
    pub access_scope: String,
    pub purpose_binding: Vec<String>,
    pub query_terms: Vec<String>,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectTypeDecl {
    pub name: String,
    pub version: String,
    pub key_field: String,
    pub description: String,
    pub properties: BTreeMap<String, PropertyDecl>,
    pub query_terms: Vec<String>,
    pub provenance_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkTypeDecl {
    pub name: String,
    pub version: String,
    pub from_type: String,
    pub to_type: String,
    pub cardinality: String,
    pub is_transitive: bool,
    pub is_causal: bool,
    pub temporal_order: bool,
    pub order_by_property: Option<String>,
    pub forward_role: Option<String>,
    pub reverse_role: Option<String>,
    pub semantic_traits: Vec<String>,
    pub description: String,
    pub causal_polarity: Option<String>,
    pub mechanism_kind: Option<String>,
    pub propagation_lag_seconds: Option<u32>,
    pub unless_guard_predicates: Vec<String>,
    pub provenance_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeSeriesSpecDecl {
    pub concept: String,
    pub version: String,
    pub aggregation: String,
    pub unit: String,
    pub cadence_seconds: u32,
    pub allow_interpolation: bool,
    pub hot_retention_days: u32,
    pub warm_retention_days: u32,
    pub cold_retention_days: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InterfaceTypeDecl {
    pub name: String,
    pub version: String,
    pub required_properties: Vec<String>,
    pub required_links: Vec<String>,
    pub supported_actions: Vec<String>,
    pub extends: Vec<String>,
    pub description: String,
    pub provenance_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InterfaceImplDecl {
    pub interface: String,
    pub object_types: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FunctionTypeDecl {
    pub name: String,
    pub version: String,
    pub kind: String,
    pub artifact_digest: String,
    pub publisher: String,
    pub execution_authority: bool,
    pub timeout_seconds: u32,
    pub max_output_bytes: u64,
    pub network_allowed: bool,
    pub credentials_allowed: bool,
    pub required_role: String,
    pub provenance_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionTypeDecl {
    pub name: String,
    pub version: String,
    pub operation: String,
    pub rollback_contract: String,
    pub irreversible: bool,
    pub default_mode: String,
    pub provenance_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OntologyCatalog {
    pub object_types: Vec<ObjectTypeDecl>,
    pub link_types: Vec<LinkTypeDecl>,
    pub interface_types: Vec<InterfaceTypeDecl>,
    pub interface_implementations: Vec<InterfaceImplDecl>,
    pub function_types: Vec<FunctionTypeDecl>,
    pub action_types: Vec<ActionTypeDecl>,
    pub time_series_specs: Vec<TimeSeriesSpecDecl>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OntologyDeclarationRef {
    pub kind: String,
    pub name: String,
    pub version: String,
    pub declaration_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OntologyRelease {
    pub schema_version: String,
    pub digest: String,
    pub declarations: Vec<OntologyDeclarationRef>,
}

impl OntologyRelease {
    #[must_use]
    pub fn to_manifest_json(&self) -> Value {
        let decls: Vec<Value> = self
            .declarations
            .iter()
            .map(|d| {
                json!({
                    "kind": d.kind,
                    "name": d.name,
                    "version": d.version,
                    "declaration_digest": d.declaration_digest
                })
            })
            .collect();
        json!({
            "schema_version": self.schema_version,
            "digest": self.digest,
            "declarations": decls
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogValidationSummary {
    pub object_type_count: usize,
    pub link_type_count: usize,
    pub interface_type_count: usize,
    pub function_type_count: usize,
    pub action_type_count: usize,
    pub isolated_object_types: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CausalTopologyEdge {
    pub from_id: String,
    pub to_id: String,
    pub link_type: String,
    pub effective_at: String,
    pub verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CausalPathVerdict {
    Proven { path: Vec<String>, hops: usize },
    Unproven { limitation: &'static str },
}

/// Pure-Rust FIPS 180-4 SHA-256 returning `sha256:<64 lowercase hex>`.
#[must_use]
pub fn sha256_prefixed(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1,
        0x923f_82a4, 0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3,
        0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786,
        0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
        0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147,
        0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13,
        0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
        0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
        0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a,
        0x5b9c_ca4f, 0x682e_6ff3, 0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208,
        0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0_u32; 64];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let off = i * 4;
            *slot = u32::from_be_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256:");
    for word in h {
        for byte in word.to_be_bytes() {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

/// Canonical JSON serialization with sorted keys and no extraneous whitespace.
#[must_use]
pub fn canonical_json_string(value: &Value) -> String {
    let mut out = String::new();
    write_canonical_json(value, &mut out);
    out
}

fn write_canonical_json(value: &Value, out: &mut String) {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            if let Ok(s) = serde_json::to_string(value) {
                out.push_str(&s);
            }
        }
        Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            for (idx, k) in keys.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                if let Ok(ks) = serde_json::to_string(*k) {
                    out.push_str(&ks);
                }
                out.push(':');
                if let Some(v) = map.get(*k) {
                    write_canonical_json(v, out);
                }
            }
            out.push('}');
        }
    }
}

#[must_use]
pub fn canonical_json_digest(value: &Value) -> String {
    sha256_prefixed(canonical_json_string(value).as_bytes())
}

#[must_use]
pub fn is_semver(s: &str) -> bool {
    let mut parts = s.split('.');
    let (Some(a), Some(b), Some(c), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    !a.is_empty()
        && !b.is_empty()
        && !c.is_empty()
        && a.bytes().all(|x| x.is_ascii_digit())
        && b.bytes().all(|x| x.is_ascii_digit())
        && c.bytes().all(|x| x.is_ascii_digit())
}

#[must_use]
pub fn is_pascal_case_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_uppercase()
        && bytes.iter().all(|b| b.is_ascii_alphanumeric())
}

#[must_use]
pub fn is_snake_case_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

#[must_use]
pub fn is_dotted_slug_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 80
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(*b, b'_' | b'.' | b'-'))
}

#[must_use]
pub fn is_sha256_digest(s: &str) -> bool {
    match s.strip_prefix("sha256:") {
        Some(hex) => {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        None => false,
    }
}

/// Validate an `OntologyCatalog` against FDAI ontology metamodel JSON Schema contracts
/// and cross-reference integrity rules.
pub fn validate_catalog(catalog: &OntologyCatalog) -> Result<CatalogValidationSummary, Vec<String>> {
    let mut errors: Vec<String> = Vec::new();
    let mut ot_map: BTreeMap<&str, &ObjectTypeDecl> = BTreeMap::new();
    let mut lt_map: BTreeMap<&str, &LinkTypeDecl> = BTreeMap::new();
    let mut at_map: BTreeMap<&str, &ActionTypeDecl> = BTreeMap::new();
    let mut it_map: BTreeMap<&str, &InterfaceTypeDecl> = BTreeMap::new();
    let mut ft_names: BTreeSet<&str> = BTreeSet::new();

    for ot in &catalog.object_types {
        if !is_pascal_case_id(&ot.name) {
            errors.push(format!("invalid ObjectType name: {}", ot.name));
        }
        if ot_map.insert(ot.name.as_str(), ot).is_some() {
            errors.push(format!("duplicate ObjectType: {}", ot.name));
        }
        if !is_semver(&ot.version) {
            errors.push(format!("ObjectType {} invalid version: {}", ot.name, ot.version));
        }
        if ot.key_field.trim().is_empty() {
            errors.push(format!("ObjectType {} missing key_field", ot.name));
        } else if !ot.properties.contains_key(ot.key_field.as_str()) {
            errors.push(format!(
                "ObjectType {} missing key_field property {}",
                ot.name, ot.key_field
            ));
        }
        if ot.properties.is_empty() {
            errors.push(format!("ObjectType {} must declare at least one property", ot.name));
        }
        for (pname, prop) in &ot.properties {
            if !ALLOWED_PROP_TYPES.contains(&prop.prop_type.as_str()) {
                errors.push(format!(
                    "ObjectType {}.{} invalid property type: {}",
                    ot.name, pname, prop.prop_type
                ));
            }
            if !prop.access_scope.is_empty()
                && !ALLOWED_ACCESS_SCOPES.contains(&prop.access_scope.as_str())
            {
                errors.push(format!(
                    "ObjectType {}.{} invalid access_scope: {}",
                    ot.name, pname, prop.access_scope
                ));
            }
        }
        match ot.provenance_hash.as_deref() {
            Some(h) if is_sha256_digest(h) => {}
            Some(_) => errors.push(format!("ObjectType {} invalid provenance content_hash", ot.name)),
            None => errors.push(format!("ObjectType {} missing provenance content_hash", ot.name)),
        }
    }

    let mut connected_ots: BTreeSet<&str> = BTreeSet::new();
    for lt in &catalog.link_types {
        if !is_snake_case_id(&lt.name) {
            errors.push(format!("invalid LinkType name: {}", lt.name));
        }
        if lt_map.insert(lt.name.as_str(), lt).is_some() {
            errors.push(format!("duplicate LinkType: {}", lt.name));
        }
        if !is_semver(&lt.version) {
            errors.push(format!("LinkType {} invalid version: {}", lt.name, lt.version));
        }
        if !ot_map.contains_key(lt.from_type.as_str()) {
            errors.push(format!("LinkType {} unknown from_type: {}", lt.name, lt.from_type));
        } else {
            connected_ots.insert(lt.from_type.as_str());
        }
        if !ot_map.contains_key(lt.to_type.as_str()) {
            errors.push(format!("LinkType {} unknown to_type: {}", lt.name, lt.to_type));
        } else {
            connected_ots.insert(lt.to_type.as_str());
        }
        if !ALLOWED_CARDINALITIES.contains(&lt.cardinality.as_str()) {
            errors.push(format!("LinkType {} invalid cardinality: {}", lt.name, lt.cardinality));
        }
        if lt.forward_role.is_some() != lt.reverse_role.is_some() {
            errors.push(format!(
                "LinkType {} must declare forward_role and reverse_role together",
                lt.name
            ));
        }
        if let Some(ref fr) = lt.forward_role {
            if !is_snake_case_id(fr) {
                errors.push(format!("LinkType {} invalid forward_role: {}", lt.name, fr));
            }
        }
        if let Some(ref rr) = lt.reverse_role {
            if !is_snake_case_id(rr) {
                errors.push(format!("LinkType {} invalid reverse_role: {}", lt.name, rr));
            }
        }
        if lt.temporal_order {
            let ord_prop = lt.order_by_property.as_deref().unwrap_or("").trim();
            if ord_prop.is_empty() {
                errors.push(format!(
                    "LinkType {} has temporal_order=true without order_by_property",
                    lt.name
                ));
            } else if let Some(target_ot) = ot_map.get(lt.to_type.as_str()) {
                match target_ot.properties.get(ord_prop) {
                    Some(prop)
                        if matches!(
                            prop.prop_type.as_str(),
                            "datetime" | "integer" | "number" | "string"
                        ) => {}
                    Some(prop) => errors.push(format!(
                        "LinkType {} order_by_property {} has non-ordered type {}",
                        lt.name, ord_prop, prop.prop_type
                    )),
                    None => errors.push(format!(
                        "LinkType {} order_by_property not found on to_type {}",
                        lt.name, lt.to_type
                    )),
                }
            }
        }
        for tr in &lt.semantic_traits {
            if !ALLOWED_SEMANTIC_TRAITS.contains(&tr.as_str()) {
                errors.push(format!("LinkType {} invalid semantic_trait: {}", lt.name, tr));
            }
        }
        if let Some(ref pol) = lt.causal_polarity {
            if !ALLOWED_CAUSAL_POLARITIES.contains(&pol.as_str()) {
                errors.push(format!("LinkType {} invalid causal_polarity: {pol}", lt.name));
            }
        }
        if let Some(ref mk) = lt.mechanism_kind {
            if !ALLOWED_MECHANISM_KINDS.contains(&mk.as_str()) {
                errors.push(format!("LinkType {} invalid mechanism_kind: {mk}", lt.name));
            }
        }
        if let Some(lag) = lt.propagation_lag_seconds {
            if lag > 86_400 {
                errors.push(format!("LinkType {} propagation_lag_seconds {} exceeds 86400", lt.name, lag));
            }
        }
        match lt.provenance_hash.as_deref() {
            Some(h) if is_sha256_digest(h) => {}
            Some(_) => errors.push(format!("LinkType {} invalid provenance content_hash", lt.name)),
            None => errors.push(format!("LinkType {} missing provenance content_hash", lt.name)),
        }
    }

    for at in &catalog.action_types {
        if !is_dotted_slug_id(&at.name) {
            errors.push(format!("invalid ActionType name: {}", at.name));
        }
        if at_map.insert(at.name.as_str(), at).is_some() {
            errors.push(format!("duplicate ActionType: {}", at.name));
        }
        if !is_semver(&at.version) {
            errors.push(format!("ActionType {} invalid version: {}", at.name, at.version));
        }
        if !ALLOWED_ACTION_OPERATIONS.contains(&at.operation.as_str()) {
            errors.push(format!("ActionType {} invalid operation: {}", at.name, at.operation));
        }
        if !ALLOWED_ROLLBACK_CONTRACTS.contains(&at.rollback_contract.as_str()) {
            errors.push(format!(
                "ActionType {} invalid rollback_contract: {}",
                at.name, at.rollback_contract
            ));
        }
        if !ALLOWED_ACTION_MODES.contains(&at.default_mode.as_str()) {
            errors.push(format!(
                "ActionType {} invalid default_mode: {}",
                at.name, at.default_mode
            ));
        }
        if at.irreversible && at.default_mode == "enforce" {
            errors.push(format!(
                "ActionType {}: irreversible ActionType MUST NOT default to enforce",
                at.name
            ));
        }
        match at.provenance_hash.as_deref() {
            Some(h) if is_sha256_digest(h) => {}
            Some(_) => errors.push(format!("ActionType {} invalid provenance content_hash", at.name)),
            None => errors.push(format!("ActionType {} missing provenance content_hash", at.name)),
        }
    }

    for it in &catalog.interface_types {
        if !is_pascal_case_id(&it.name) {
            errors.push(format!("invalid InterfaceType name: {}", it.name));
        }
        if it_map.insert(it.name.as_str(), it).is_some() {
            errors.push(format!("duplicate InterfaceType: {}", it.name));
        }
        if !is_semver(&it.version) {
            errors.push(format!("InterfaceType {} invalid version: {}", it.name, it.version));
        }
        for lk in &it.required_links {
            if !lt_map.contains_key(lk.as_str()) {
                errors.push(format!("InterfaceType {} unknown required_link: {}", it.name, lk));
            }
        }
        for ac in &it.supported_actions {
            if !at_map.contains_key(ac.as_str()) {
                errors.push(format!("InterfaceType {} unknown supported_action: {}", it.name, ac));
            }
        }
        match it.provenance_hash.as_deref() {
            Some(h) if is_sha256_digest(h) => {}
            Some(_) => errors.push(format!("InterfaceType {} invalid provenance content_hash", it.name)),
            None => errors.push(format!("InterfaceType {} missing provenance content_hash", it.name)),
        }
    }
    for it in &catalog.interface_types {
        for parent in &it.extends {
            if !it_map.contains_key(parent.as_str()) {
                errors.push(format!("InterfaceType {} extends unknown interface: {}", it.name, parent));
            }
        }
        let mut stack: Vec<&str> = it.extends.iter().map(String::as_str).collect();
        let mut visited: BTreeSet<&str> = BTreeSet::new();
        while let Some(cur) = stack.pop() {
            if cur == it.name.as_str() {
                errors.push(format!("cyclic InterfaceType extends detected at {}", it.name));
                break;
            }
            if visited.insert(cur) {
                if let Some(parent_it) = it_map.get(cur) {
                    for gp in &parent_it.extends {
                        stack.push(gp.as_str());
                    }
                }
            }
        }
    }

    for imp in &catalog.interface_implementations {
        let Some(iface) = it_map.get(imp.interface.as_str()) else {
            errors.push(format!("InterfaceImplementation references unknown interface: {}", imp.interface));
            continue;
        };
        let mut all_req_props: BTreeSet<&str> = BTreeSet::new();
        let mut iface_stack: Vec<&InterfaceTypeDecl> = vec![*iface];
        let mut seen_ifaces: BTreeSet<&str> = BTreeSet::new();
        while let Some(cur_it) = iface_stack.pop() {
            if !seen_ifaces.insert(cur_it.name.as_str()) {
                continue;
            }
            for rp in &cur_it.required_properties {
                all_req_props.insert(rp.as_str());
            }
            for p_name in &cur_it.extends {
                if let Some(p_it) = it_map.get(p_name.as_str()) {
                    iface_stack.push(*p_it);
                }
            }
        }
        for ot_name in &imp.object_types {
            let Some(ot) = ot_map.get(ot_name.as_str()) else {
                errors.push(format!(
                    "InterfaceImplementation {} references unknown ObjectType: {}",
                    imp.interface, ot_name
                ));
                continue;
            };
            for req_prop in &all_req_props {
                if !ot.properties.contains_key(*req_prop) {
                    errors.push(format!(
                        "ObjectType {} implementing {} is missing required property {}",
                        ot_name, imp.interface, req_prop
                    ));
                }
            }
        }
    }

    for ft in &catalog.function_types {
        if !is_dotted_slug_id(&ft.name) {
            errors.push(format!("invalid FunctionType name: {}", ft.name));
        }
        if !ft_names.insert(ft.name.as_str()) {
            errors.push(format!("duplicate FunctionType: {}", ft.name));
        }
        if !is_semver(&ft.version) {
            errors.push(format!("FunctionType {} invalid version: {}", ft.name, ft.version));
        }
        if !ALLOWED_FUNCTION_KINDS.contains(&ft.kind.as_str()) {
            errors.push(format!("FunctionType {} invalid kind: {}", ft.name, ft.kind));
        }
        if ft.execution_authority {
            errors.push(format!(
                "FunctionType {} violates constitution: execution_authority MUST be false",
                ft.name
            ));
        }
        if !is_sha256_digest(&ft.artifact_digest) {
            errors.push(format!("FunctionType {} invalid artifact_digest", ft.name));
        }
        if ft.timeout_seconds == 0 || ft.timeout_seconds > 300 {
            errors.push(format!(
                "FunctionType {} timeout_seconds {} out of 1..=300 bounds",
                ft.name, ft.timeout_seconds
            ));
        }
        if ft.max_output_bytes == 0 || ft.max_output_bytes > 5_000_000 {
            errors.push(format!(
                "FunctionType {} max_output_bytes {} out of 1..=5000000 bounds",
                ft.name, ft.max_output_bytes
            ));
        }
        if !ft.required_role.is_empty()
            && !ALLOWED_ACCESS_SCOPES.contains(&ft.required_role.as_str())
        {
            errors.push(format!(
                "FunctionType {} invalid required_role: {}",
                ft.name, ft.required_role
            ));
        }
        match ft.provenance_hash.as_deref() {
            Some(h) if is_sha256_digest(h) => {}
            Some(_) => errors.push(format!("FunctionType {} invalid provenance content_hash", ft.name)),
            None => errors.push(format!("FunctionType {} missing provenance content_hash", ft.name)),
        }
    }

    let mut ts_concepts: BTreeSet<&str> = BTreeSet::new();
    for ts in &catalog.time_series_specs {
        if ts.concept.trim().is_empty() || ts.concept.len() > 128 {
            errors.push(format!("TimeSeriesSpec invalid concept: {}", ts.concept));
        }
        if !ts_concepts.insert(ts.concept.as_str()) {
            errors.push(format!("duplicate TimeSeriesSpec: {}", ts.concept));
        }
        if !is_semver(&ts.version) {
            errors.push(format!("TimeSeriesSpec {} invalid version: {}", ts.concept, ts.version));
        }
        if !ALLOWED_TS_AGGREGATIONS.contains(&ts.aggregation.as_str()) {
            errors.push(format!("TimeSeriesSpec {} invalid aggregation: {}", ts.concept, ts.aggregation));
        }
        if ts.allow_interpolation {
            errors.push(format!("TimeSeriesSpec {} MUST set allow_interpolation=false", ts.concept));
        }
        if ts.cadence_seconds == 0 || ts.cadence_seconds > 86_400 {
            errors.push(format!("TimeSeriesSpec {} cadence_seconds out of 1..=86400", ts.concept));
        }
        if ts.hot_retention_days == 0
            || ts.warm_retention_days < ts.hot_retention_days
            || ts.cold_retention_days < ts.warm_retention_days
        {
            errors.push(format!("TimeSeriesSpec {} invalid hot/warm/cold retention ordering", ts.concept));
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    let isolated_object_types: Vec<String> = ot_map
        .keys()
        .filter(|name| !connected_ots.contains(**name))
        .map(|name| (*name).to_string())
        .collect();

    Ok(CatalogValidationSummary {
        object_type_count: catalog.object_types.len(),
        link_type_count: catalog.link_types.len(),
        interface_type_count: catalog.interface_types.len(),
        function_type_count: catalog.function_types.len(),
        action_type_count: catalog.action_types.len(),
        isolated_object_types,
    })
}

/// Build one deterministic content-addressed `OntologyRelease` over all declarations.
#[must_use]
pub fn build_ontology_release(catalog: &OntologyCatalog) -> OntologyRelease {
    let mut declarations: Vec<OntologyDeclarationRef> = Vec::with_capacity(
        catalog.object_types.len()
            + catalog.link_types.len()
            + catalog.action_types.len()
            + catalog.interface_types.len()
            + catalog.function_types.len(),
    );

    for ot in &catalog.object_types {
        let mut props = Map::new();
        for (k, p) in &ot.properties {
            props.insert(
                k.clone(),
                json!({
                    "type": p.prop_type,
                    "required": p.required,
                    "access_scope": if p.access_scope.is_empty() { "reader" } else { p.access_scope.as_str() },
                    "purpose_binding": p.purpose_binding,
                }),
            );
        }
        let payload = json!({
            "kind": "object_type",
            "name": ot.name,
            "version": ot.version,
            "key": ot.key_field,
            "description": ot.description,
            "properties": Value::Object(props),
        });
        declarations.push(OntologyDeclarationRef {
            kind: String::from("object_type"),
            name: ot.name.clone(),
            version: ot.version.clone(),
            declaration_digest: canonical_json_digest(&payload),
        });
    }

    for lt in &catalog.link_types {
        let payload = json!({
            "kind": "link_type",
            "name": lt.name,
            "version": lt.version,
            "from_type": lt.from_type,
            "to_type": lt.to_type,
            "cardinality": lt.cardinality,
            "is_transitive": lt.is_transitive,
            "is_causal": lt.is_causal,
            "temporal_order": lt.temporal_order,
            "order_by_property": lt.order_by_property,
            "forward_role": lt.forward_role,
            "reverse_role": lt.reverse_role,
            "semantic_traits": lt.semantic_traits,
        });
        declarations.push(OntologyDeclarationRef {
            kind: String::from("link_type"),
            name: lt.name.clone(),
            version: lt.version.clone(),
            declaration_digest: canonical_json_digest(&payload),
        });
    }

    for at in &catalog.action_types {
        let payload = json!({
            "kind": "action_type",
            "name": at.name,
            "version": at.version,
            "operation": at.operation,
            "rollback_contract": at.rollback_contract,
            "irreversible": at.irreversible,
            "default_mode": at.default_mode,
        });
        declarations.push(OntologyDeclarationRef {
            kind: String::from("action_type"),
            name: at.name.clone(),
            version: at.version.clone(),
            declaration_digest: canonical_json_digest(&payload),
        });
    }

    for it in &catalog.interface_types {
        let payload = json!({
            "kind": "interface_type",
            "name": it.name,
            "version": it.version,
            "required_properties": it.required_properties,
            "required_links": it.required_links,
            "supported_actions": it.supported_actions,
            "extends": it.extends,
        });
        declarations.push(OntologyDeclarationRef {
            kind: String::from("interface_type"),
            name: it.name.clone(),
            version: it.version.clone(),
            declaration_digest: canonical_json_digest(&payload),
        });
    }

    for ft in &catalog.function_types {
        let payload = json!({
            "kind": "function_type",
            "name": ft.name,
            "version": ft.version,
            "function_kind": ft.kind,
            "artifact_digest": ft.artifact_digest,
            "publisher": ft.publisher,
            "execution_authority": false,
        });
        declarations.push(OntologyDeclarationRef {
            kind: String::from("function_type"),
            name: ft.name.clone(),
            version: ft.version.clone(),
            declaration_digest: canonical_json_digest(&payload),
        });
    }

    for imp in &catalog.interface_implementations {
        let mut sorted_ots = imp.object_types.clone();
        sorted_ots.sort();
        let payload = json!({
            "kind": "interface_implementation",
            "interface": imp.interface,
            "object_types": sorted_ots,
        });
        declarations.push(OntologyDeclarationRef {
            kind: String::from("interface_implementation"),
            name: imp.interface.clone(),
            version: String::from("1.0.0"),
            declaration_digest: canonical_json_digest(&payload),
        });
    }

    declarations.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.version.cmp(&b.version))
    });

    let decls_val = Value::Array(
        declarations
            .iter()
            .map(|d| {
                json!({
                    "kind": d.kind,
                    "name": d.name,
                    "version": d.version,
                    "declaration_digest": d.declaration_digest,
                })
            })
            .collect(),
    );
    let digest = canonical_json_digest(&decls_val);
    OntologyRelease {
        schema_version: String::from("1.0.0"),
        digest,
        declarations,
    }
}

/// Render a deterministic Mermaid `classDiagram` for the given ontology catalog.
pub fn render_ontology_mermaid(
    catalog: &OntologyCatalog,
    include_properties: bool,
    property_limit: usize,
) -> Result<String, &'static str> {
    if property_limit == 0 {
        return Err("property_limit MUST be >= 1");
    }
    let mut lines: Vec<String> = vec![String::from("classDiagram")];

    let mut sorted_ots: Vec<&ObjectTypeDecl> = catalog.object_types.iter().collect();
    sorted_ots.sort_by(|a, b| a.name.cmp(&b.name));
    for ot in sorted_ots {
        lines.push(format!("    class {} {{", ot.name));
        if include_properties {
            for (pname, prop) in ot.properties.iter().take(property_limit) {
                let req = if prop.required { "*" } else { "" };
                lines.push(format!("        +{} {}{}", prop.prop_type, pname, req));
            }
        }
        lines.push(String::from("    }"));
    }

    let mut sorted_lts: Vec<&LinkTypeDecl> = catalog.link_types.iter().collect();
    sorted_lts.sort_by(|a, b| a.name.cmp(&b.name));
    for lt in sorted_lts {
        let arrow = if lt.is_causal { "..>" } else { "-->" };
        lines.push(format!("    {} {} {} : {}", lt.from_type, arrow, lt.to_type, lt.name));
    }

    let mut rendered = lines.join("\n");
    rendered.push('\n');
    Ok(rendered)
}

/// Bounded BFS directed causal topology path verification with time-window and verification guards.
pub fn verify_causal_topology_path(
    edges: &[CausalTopologyEdge],
    cause_id: &str,
    effect_id: &str,
    cutoff_iso: &str,
    window_start_iso: &str,
    max_depth: usize,
    max_visited: usize,
) -> Result<CausalPathVerdict, &'static str> {
    let cause = cause_id.trim();
    let effect = effect_id.trim();
    if cause.is_empty() || effect.is_empty() {
        return Err("causal topology cause_id and effect_id MUST be non-empty");
    }
    if cause == effect {
        return Ok(CausalPathVerdict::Proven {
            path: vec![cause.to_string()],
            hops: 0,
        });
    }
    let depth_cap = max_depth.clamp(1, MAX_CAUSAL_DEPTH);
    let visited_cap = max_visited.clamp(1, MAX_CAUSAL_VISITED);

    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in edges {
        if !edge.verified {
            continue;
        }
        if !cutoff_iso.is_empty() && edge.effective_at.as_str() > cutoff_iso {
            continue;
        }
        if !window_start_iso.is_empty() && edge.effective_at.as_str() < window_start_iso {
            continue;
        }
        adj.entry(edge.from_id.as_str())
            .or_default()
            .push(edge.to_id.as_str());
    }

    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut queue: VecDeque<(&str, Vec<String>)> = VecDeque::new();
    visited.insert(cause);
    queue.push_back((cause, vec![cause.to_string()]));
    let mut hit_limit = false;

    while let Some((curr, path)) = queue.pop_front() {
        let depth = path.len().saturating_sub(1);
        if depth >= depth_cap {
            if adj.get(curr).is_some_and(|n| !n.is_empty()) {
                hit_limit = true;
            }
            continue;
        }
        if let Some(neighbors) = adj.get(curr) {
            for &next in neighbors {
                let mut next_path = path.clone();
                next_path.push(next.to_string());
                if next == effect {
                    let hops = next_path.len().saturating_sub(1);
                    return Ok(CausalPathVerdict::Proven {
                        path: next_path,
                        hops,
                    });
                }
                if visited.len() >= visited_cap {
                    hit_limit = true;
                    continue;
                }
                if visited.insert(next) {
                    queue.push_back((next, next_path));
                }
            }
        }
    }

    Ok(CausalPathVerdict::Unproven {
        limitation: if hit_limit {
            "topology_path_limit_exceeded"
        } else {
            "causal_dependency_path_unproven"
        },
    })
}

/// Native Pure-Rust Ontology Function Registry enforcing `execution_authority == false`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeOntologyFunctionRegistry {
    functions: BTreeMap<String, FunctionTypeDecl>,
}

impl NativeOntologyFunctionRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, decl: FunctionTypeDecl) -> Result<(), &'static str> {
        if !is_dotted_slug_id(&decl.name) {
            return Err("invalid ontology function name");
        }
        if !is_semver(&decl.version) {
            return Err("invalid ontology function version");
        }
        if !ALLOWED_FUNCTION_KINDS.contains(&decl.kind.as_str()) {
            return Err("invalid ontology function kind");
        }
        if decl.execution_authority {
            return Err("ontology function MUST NOT claim execution_authority");
        }
        if !is_sha256_digest(&decl.artifact_digest) {
            return Err("invalid ontology function artifact_digest");
        }
        self.functions.insert(decl.name.clone(), decl);
        Ok(())
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&FunctionTypeDecl> {
        self.functions.get(name)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.functions.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.functions.is_empty()
    }

    #[must_use]
    pub fn list_names(&self) -> Vec<String> {
        self.functions.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_catalog() -> OntologyCatalog {
        let mut r_props = BTreeMap::new();
        r_props.insert(
            String::from("id"),
            PropertyDecl {
                prop_type: String::from("string"),
                required: true,
                access_scope: String::from("reader"),
                ..Default::default()
            },
        );
        let mut i_props = BTreeMap::new();
        i_props.insert(
            String::from("id"),
            PropertyDecl {
                prop_type: String::from("string"),
                required: true,
                access_scope: String::from("reader"),
                ..Default::default()
            },
        );
        OntologyCatalog {
            object_types: vec![
                ObjectTypeDecl {
                    name: String::from("Resource"),
                    version: String::from("1.0.0"),
                    key_field: String::from("id"),
                    description: String::from("Cloud resource"),
                    properties: r_props,
                    provenance_hash: Some(sha256_prefixed(b"Resource")),
                    ..Default::default()
                },
                ObjectTypeDecl {
                    name: String::from("Incident"),
                    version: String::from("1.0.0"),
                    key_field: String::from("id"),
                    description: String::from("Operational incident"),
                    properties: i_props,
                    provenance_hash: Some(sha256_prefixed(b"Incident")),
                    ..Default::default()
                },
            ],
            link_types: vec![LinkTypeDecl {
                name: String::from("incident_affects_resource"),
                version: String::from("1.0.0"),
                from_type: String::from("Incident"),
                to_type: String::from("Resource"),
                cardinality: String::from("many_to_many"),
                is_transitive: false,
                is_causal: false,
                temporal_order: false,
                order_by_property: None,
                forward_role: Some(String::from("affects")),
                reverse_role: Some(String::from("affected_by_incident")),
                semantic_traits: vec![String::from("dependency")],
                description: String::from("Incident affects resource"),
                causal_polarity: Some(String::from("excitatory")),
                mechanism_kind: Some(String::from("linear")),
                propagation_lag_seconds: Some(60),
                unless_guard_predicates: vec![],
                provenance_hash: Some(sha256_prefixed(b"incident_affects_resource")),
            }],
            interface_types: vec![InterfaceTypeDecl {
                name: String::from("Identifiable"),
                version: String::from("1.0.0"),
                required_properties: vec![String::from("id")],
                provenance_hash: Some(sha256_prefixed(b"Identifiable")),
                ..Default::default()
            }],
            interface_implementations: vec![InterfaceImplDecl {
                interface: String::from("Identifiable"),
                object_types: vec![String::from("Resource"), String::from("Incident")],
            }],
            function_types: vec![FunctionTypeDecl {
                name: String::from("query.manifest"),
                version: String::from("1.0.0"),
                kind: String::from("query"),
                artifact_digest: sha256_prefixed(b"query.manifest"),
                publisher: String::from("fdai"),
                execution_authority: false,
                timeout_seconds: 30,
                max_output_bytes: 262_144,
                network_allowed: false,
                credentials_allowed: false,
                required_role: String::from("reader"),
                provenance_hash: Some(sha256_prefixed(b"query.manifest")),
            }],
            action_types: vec![ActionTypeDecl {
                name: String::from("ops.restart-service"),
                version: String::from("1.0.0"),
                operation: String::from("restart"),
                rollback_contract: String::from("state_forward_only"),
                irreversible: false,
                default_mode: String::from("shadow"),
                provenance_hash: Some(sha256_prefixed(b"ops.restart-service")),
            }],
            time_series_specs: vec![],
        }
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_prefixed(b""),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_prefixed(b"abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn validate_and_release_are_deterministic_and_fail_closed() {
        let cat = sample_catalog();
        let summary = validate_catalog(&cat);
        assert!(summary.is_ok());
        if let Ok(s) = summary {
            assert_eq!(s.object_type_count, 2);
            assert_eq!(s.link_type_count, 1);
            assert!(s.isolated_object_types.is_empty());
        }
        let rel1 = build_ontology_release(&cat);
        let rel2 = build_ontology_release(&cat);
        assert_eq!(rel1, rel2);
        assert!(is_sha256_digest(&rel1.digest));

        let mut bad = cat.clone();
        bad.function_types[0].execution_authority = true;
        assert!(validate_catalog(&bad).is_err());

        // Red-team ONT-RT-10/11: missing provenance, cyclic extends, irreversible enforce must fail closed
        let mut no_prov = cat.clone();
        no_prov.object_types[0].provenance_hash = None;
        assert!(validate_catalog(&no_prov).is_err());

        let mut irrev_enf = cat.clone();
        irrev_enf.action_types[0].irreversible = true;
        irrev_enf.action_types[0].default_mode = String::from("enforce");
        assert!(validate_catalog(&irrev_enf).is_err());

        // Red-team ONT-RT-12: interface_implementations change must change release digest
        let mut changed_impl = cat.clone();
        changed_impl.interface_implementations[0].object_types.pop();
        let rel_changed = build_ontology_release(&changed_impl);
        assert_ne!(rel1.digest, rel_changed.digest);
    }

    #[test]
    fn mermaid_and_causal_path_verification_work() {
        let cat = sample_catalog();
        let mmd = render_ontology_mermaid(&cat, true, 5);
        assert!(mmd.is_ok());
        if let Ok(text) = mmd {
            assert!(text.starts_with("classDiagram\n"));
            assert!(text.contains("class Resource {"));
            assert!(text.contains("Incident --> Resource : incident_affects_resource"));
        }

        let edges = vec![
            CausalTopologyEdge {
                from_id: String::from("a"),
                to_id: String::from("b"),
                link_type: String::from("depends_on"),
                effective_at: String::from("2026-11-28T01:00:00Z"),
                verified: true,
            },
            CausalTopologyEdge {
                from_id: String::from("b"),
                to_id: String::from("c"),
                link_type: String::from("depends_on"),
                effective_at: String::from("2026-11-28T01:05:00Z"),
                verified: true,
            },
        ];
        let verdict = verify_causal_topology_path(
            &edges,
            "a",
            "c",
            "2026-11-28T02:00:00Z",
            "2026-11-28T00:00:00Z",
            4,
            100,
        );
        assert_eq!(
            verdict,
            Ok(CausalPathVerdict::Proven {
                path: vec![String::from("a"), String::from("b"), String::from("c")],
                hops: 2,
            })
        );
    }

    #[test]
    fn function_registry_rejects_execution_authority() {
        let mut reg = NativeOntologyFunctionRegistry::new();
        let mut f = sample_catalog().function_types[0].clone();
        assert_eq!(reg.register(f.clone()), Ok(()));
        assert_eq!(reg.len(), 1);
        f.execution_authority = true;
        assert!(reg.register(f).is_err());
    }
}
