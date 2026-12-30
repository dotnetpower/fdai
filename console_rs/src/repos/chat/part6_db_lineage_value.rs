// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part6_db_lineage_value` split from `chat`.

#[allow(unused_imports)]
use super::*;

pub fn build_db_lineage_value(ev: &ChatDbEvidence, selected_node: &str) -> Value {
    let mut nodes: Vec<Value> = Vec::new();
    for r in ev
        .matched_resources
        .iter()
        .filter(|r| !r.id.to_ascii_lowercase().contains("/roleassignments/"))
        .take(4)
    {
        let idx = nodes.len();
        let short = short_resource_id(&display_name_for_entity(&r.id, &r.object_type, &r.name));
        let type_ko = human_object_type_ko(&r.object_type);
        let loc_ko = human_location_ko(&r.location);
        let role = if idx == 0 {
            format!("핵심 대상 · {type_ko} · 갱신 {}회", r.revision)
        } else {
            format!("연관 리소스 · {type_ko} · 갱신 {}회", r.revision)
        };
        let detail = format!("실측 관측 · {loc_ko} · {type_ko}");
        nodes.push(json!({
            "name": short,
            "id": r.id,
            "type": type_ko,
            "role": role,
            "icon": icon_for_resource(&r.id),
            "detail": detail
        }));
    }
    let edges: Vec<Value> = ev
        .matched_links
        .iter()
        .take(6)
        .map(|l| {
            json!({
                "link_type": l.link_type,
                "from": display_name_for_entity(&l.from_id, "", &l.from_id),
                "to": display_name_for_entity(&l.to_id, "", &l.to_id)
            })
        })
        .collect();

    json!({
        "selected": selected_node,
        "source": "postgres-direct",
        "nodes": nodes,
        "edges": edges
    })
}

pub fn short_id_label(raw: &str) -> String {
    display_name_for_entity(raw, "", raw)
}

pub fn short_hash_prefix(raw: &str) -> String {
    hash_prefix(raw)
}
