pub const MAX_VISITED: i64 = 1000;
pub const MAX_DEPTH: i64 = 4;

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[allow(clippy::type_complexity)]
pub fn causal_topology_limitation(mut topology: String, mut cause_id: String, mut effect_id: String, mut cutoff: String, mut window_start: String) -> Result<Option<String>, &'static str> {
    if cause_id.trim().is_empty() || effect_id.trim().is_empty() {
        return Err("causal topology cause_id and effect_id MUST be non-empty");
    }
    let edges: Vec<crate::ontology_catalog::CausalTopologyEdge> = serde_json::from_str::<serde_json::Value>(&topology)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .map(|arr| {
            arr.into_iter()
                .filter_map(|item| {
                    let from_id = item.get("from_id")?.as_str()?.to_string();
                    let to_id = item.get("to_id")?.as_str()?.to_string();
                    let link_type = item
                        .get("link_type")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("depends_on")
                        .to_string();
                    let effective_at = item
                        .get("effective_at")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let verified = item
                        .get("verified")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(true);
                    Some(crate::ontology_catalog::CausalTopologyEdge {
                        from_id,
                        to_id,
                        link_type,
                        effective_at,
                        verified,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    match crate::ontology_catalog::verify_causal_topology_path(
        &edges,
        &cause_id,
        &effect_id,
        &cutoff,
        &window_start,
        crate::ontology_catalog::MAX_CAUSAL_DEPTH,
        crate::ontology_catalog::MAX_CAUSAL_VISITED,
    )? {
        crate::ontology_catalog::CausalPathVerdict::Proven { .. } => Ok(None),
        crate::ontology_catalog::CausalPathVerdict::Unproven { limitation } => {
            Ok(Some(String::from(limitation)))
        }
    }
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn verified_at(mut link: String, mut view: String, mut effective_before: String) -> bool {
    if link.trim().is_empty() {
        return false;
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&link) else {
        return false;
    };
    let verified = val
        .get("verified")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if !verified {
        return false;
    }
    if !effective_before.trim().is_empty() {
        if let Some(ts) = val.get("effective_at").and_then(serde_json::Value::as_str) {
            if ts > effective_before.trim() {
                return false;
            }
        }
    }
    if !view.trim().is_empty() {
        if let Some(v) = val.get("view").and_then(serde_json::Value::as_str) {
            return v == view.trim();
        }
    }
    true
}

