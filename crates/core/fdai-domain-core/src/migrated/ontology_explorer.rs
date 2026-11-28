#[derive(Clone, Debug, Default, PartialEq)]
pub struct OntologyGraphRender {
    pub mermaid: String,
    pub object_type_count: i64,
    pub link_type_count: i64,
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
pub fn render_ontology_mermaid(mut object_types: Vec<String>, mut link_types: Vec<String>, mut include_properties: bool, mut property_limit: i64) -> Result<OntologyGraphRender, &'static str> {
    if property_limit < 1_i64 {
        return Err("property_limit MUST be >= 1");
    }
    let mut lines: Vec<String> = vec![String::from("classDiagram")];
    for ot in sorted_by_name(object_types.clone()) {
        let class_name = ot.split('|').next().unwrap_or(ot.as_str()).trim();
        if class_name.is_empty() {
            continue;
        }
        lines.push(format!("    class {class_name} {{"));
        if include_properties {
            for prop_line in property_lines(ot.clone(), property_limit) {
                lines.push(prop_line);
            }
        }
        lines.push(String::from("    }"));
    }
    for link in sorted_by_name(link_types.clone()) {
        let rendered = edge_line(link);
        if !rendered.is_empty() {
            lines.push(rendered);
        }
    }
    let mut mermaid = lines.join("\n");
    mermaid.push('\n');
    Ok(OntologyGraphRender {
        mermaid,
        object_type_count: object_types.len() as i64,
        link_type_count: link_types.len() as i64,
    })
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn property_lines(mut ot: String, mut limit: i64) -> Vec<String> {
    if ot.is_empty() || limit < 1 {
        return Vec::new();
    }
    let cap = usize::try_from(limit).unwrap_or(0);
    let Some((_, props_csv)) = ot.split_once('|') else {
        return Vec::new();
    };
    props_csv
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .take(cap)
        .map(|p| format!("        +{p}"))
        .collect()
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn edge_line(mut link: String) -> String {
    let trimmed = link.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let parts: Vec<&str> = trimmed.split('|').map(str::trim).collect();
    if parts.len() >= 3 && !parts[0].is_empty() && !parts[1].is_empty() && !parts[2].is_empty() {
        return format!("    {} --> {} : {}", parts[0], parts[2], parts[1]);
    }
    format!("    {trimmed}")
}

#[allow(clippy::all, unused_variables, unused_mut, unused_parens, unused_assignments, unreachable_code)]
#[must_use]
pub fn sorted_by_name(mut items: Vec<String>) -> Vec<String> {
    items.sort();
    items
}

pub const PUBLIC_EXPORTS: &[&str] = &["OntologyGraphRender", "render_ontology_mermaid"];
