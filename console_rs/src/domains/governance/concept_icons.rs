// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Plain drawings for FDAI concepts on the ontology screen.
//!
//! A concept such as a cause hypothesis is not an Azure product, so it never borrows a product
//! logo. The list of concepts per drawing is `CONCEPT_ICONS` in `ontology/00-concepts.js`.

use super::*;
use axum::response::IntoResponse;

/// Name of the drawing and its lines on a 24 by 24 grid.
const DRAWINGS: &[(&str, &str)] = &[
    ("action", "M7 5l11 7-11 7z"),
    ("agent", "M6 9h12v9H6zM12 9V5.5M12 5.5a.9.9 0 1 0 0-1.8.9.9 0 0 0 0 1.8M9.5 13v1.2M14.5 13v1.2M3.5 12v3M20.5 12v3"),
    ("business", "M4 20V8l8-4 8 4v12zM9.5 20v-5h5v5M8 11h1.5M14.5 11H16"),
    ("calendar", "M4.5 6h15v14h-15zM4.5 10.5h15M8.5 3.5V8M15.5 3.5V8M9 15l2 2 4-3.5"),
    ("change", "M4 8.5h14M14.5 5L18 8.5 14.5 12M20 15.5H6M9.5 12L6 15.5 9.5 19"),
    ("chat", "M4 5h16v11h-9l-4.5 4v-4H4zM8 9h8M8 12.3h5"),
    ("code", "M8.5 7L3.5 12l5 5M15.5 7l5 5-5 5M13.5 4.5l-3 15"),
    ("concept", "M12 4l8 8-8 8-8-8z"),
    ("conflict", "M3.5 12H10M7 8.5l3.5 3.5L7 15.5M20.5 12H14M17 8.5L13.5 12l3.5 3.5M12 4v3M12 17v3"),
    ("cost", "M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16M14.8 9.3c-.5-1-1.5-1.5-2.8-1.5-1.6 0-2.7.8-2.7 2 0 2.9 5.5 1.4 5.5 4.3 0 1.3-1.2 2.1-2.8 2.1-1.4 0-2.5-.6-3-1.700M12 6.200v11.6"),
    ("decision", "M12 3.500l8.5 8.5-8.5 8.500L3.5 12zM8.8 12.200l2.3 2.3 4.2-4.5"),
    ("drift", "M3.5 17.500h3M9 17.500h3M14.5 17.500h3M3.5 14C9 14 11 6.5 20 6.500M16.8 3.500l3.2 3-3.2 3"),
    ("empty", "M4 8.500V4.500h4M16 4.500h4v4M20 15.500v4h-4M8 19.500H4v-4M9 12h6"),
    ("environment", "M12 4l8.5 4.500L12 13 3.5 8.500zM3.5 12.200L12 16.700l8.5-4.500M3.5 15.900L12 20.400l8.5-4.5"),
    ("evidence", "M6 3.500h8l4.5 4.500v12.500H6zM14 3.500V8h4.500M9 14.500l2.2 2.2 4-4.4"),
    ("experiment", "M9 3.500h6M10 3.500v6L5 18.500a1.4 1.4 0 0 0 1.2 2h11.600a1.4 1.4 0 0 0 1.2-2L14 9.500v-6M7.5 15h9"),
    ("finding", "M12 18.500a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13M12 3v5M12 16v5M3 12h5M16 12h5"),
    ("goal", "M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8M12 12h.01"),
    ("hypothesis", "M10.5 18a7.5 7.5 0 1 0 0-15 7.5 7.5 0 0 0 0 15M16 16l5 5M8.2 8.700a2.3 2.3 0 1 1 3.3 2.100c-.7.4-1 .8-1 1.500M10.5 14.500h.01"),
    ("idea", "M9 17.500h6M10 20.500h4M9 17.500c0-2-3-3.3-3-7a6 6 0 0 1 12 0c0 3.7-3 5-3 7"),
    ("incident", "M12 4l9 16H3zM12 10v4.500M12 17.300h.01"),
    ("key", "M8 16.500a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9M12.5 12H21M17.5 12v3.500M20.5 12v2.5"),
    ("link", "M10 14.500l4.5-5M9 10.500l-3 3a3.5 3.5 0 0 0 5 5l2.5-2.500M15 13.500l3-3a3.5 3.5 0 0 0-5-5L10.5 8"),
    ("measure", "M4 17.500a8.5 8.5 0 1 1 16 0M12 15l3.5-5M12 15h.01M7 13.500h.01M17 13.500h.01"),
    ("notice", "M4 10v4h3.500L17 18.500v-13L7.5 10zM8.5 14.500l1.2 5h2.500l-1-3.800M20 10.500v3"),
    ("path", "M5.5 19.500a2 2 0 1 0 0-4 2 2 0 0 0 0 4M18.5 8.500a2 2 0 1 0 0-4 2 2 0 0 0 0 4M7.5 17.500H15a2.7 2.7 0 0 0 0-5.500H9a2.7 2.7 0 0 1 0-5.500h7.5"),
    ("pattern", "M4.5 4.500h6v6h-6zM13.5 4.500h6v6h-6zM4.5 13.500h6v6h-6zM13.5 13.500h6v6h-6z"),
    ("person", "M12 11.500a4 4 0 1 0 0-8 4 4 0 0 0 0 8M4.5 20.500c.5-4 3.5-6 7.5-6s7 2 7.5 6"),
    ("policy", "M5 4.500h5.500c1 0 1.5.6 1.5 1.500v13.500c0-.9-.6-1.5-1.5-1.500H5zM19 4.500h-5.500c-1 0-1.5.6-1.5 1.500v13.500c0-.9.6-1.5 1.5-1.500H19z"),
    ("recovery", "M4.5 12a7.5 7.5 0 1 0 2.5-5.600L4.5 8.700M4.5 4v4.700h4.7"),
    ("resource", "M12 3.500l7.5 4.200v8.600L12 20.500l-7.5-4.200V7.700zM4.5 7.700L12 12l7.5-4.300M12 12v8.5"),
    ("rule", "M4 6.500l1.5 1.500L8 5M4 12.500l1.5 1.500L8 11M4 18.500l1.5 1.500L8 17M11.5 6.500H20M11.5 12.500H20M11.5 18.500H20"),
    ("scope", "M12 14a2 2 0 1 0 0-4 2 2 0 0 0 0 4M4 8.500V4h4.500M15.5 4H20v4.500M20 15.500V20h-4.500M8.5 20H4v-4.5"),
    ("shield", "M12 3.500l7.5 2.800V12c0 4.5-3.2 7.3-7.5 8.700C7.7 19.3 4.5 16.5 4.5 12V6.300zM8.8 12l2.3 2.3 4.2-4.5"),
    ("signal", "M3 12h4l2.5-6.5 4.5 13L16.5 12H21"),
    ("threat", "M12 3.500l7.5 2.800V12c0 4.5-3.2 7.3-7.5 8.700C7.7 19.3 4.5 16.5 4.5 12V6.300zM12 8v5M12 16h.01"),
    ("trend", "M4 4.500v15.500h16M7.5 15.500l4-4.5 3 2.5 5-6.500M15.7 7h3.800v3.8"),
    ("type", "M4 4.500h7.500L20.5 13 13 20.5 4 11.500zM8 8.500h.01"),
    ("workflow", "M4 4h6v5H4zM14 15h6v5h-6zM4 15h6v5H4zM7 9v6M10 17.500h4"),
];

/// One tone that is readable on the light and on the dark card.
const INK: &str = "#6b7f95";

fn drawing(file: &str) -> Option<String> {
    let name = file.strip_suffix(".svg")?;
    let (_, lines) = DRAWINGS.iter().find(|(n, _)| *n == name)?;
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-3 -3 30 30"><rect x="-3" y="-3" width="30" height="30" rx="7" fill="{INK}" fill-opacity=".14"/><path d="{lines}" fill="none" stroke="{INK}" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    ))
}

async fn serve(AxumPath(file): AxumPath<String>) -> Response {
    match drawing(&file) {
        Some(svg) => (
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CACHE_CONTROL, "public, max-age=3600"),
            ],
            svg,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/concept-icons/{file}", get(serve))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// `icon: ["Concept", ...]` lines of the script.
    fn listed() -> HashMap<String, String> {
        let script = include_str!("../../../templates/governance/scripts/ontology/00-concepts.js");
        let from = script.find("const CONCEPT_ICONS = {").expect("the list of icons");
        let list = &script[from..from + script[from..].find("};").expect("the end of the list")];
        let mut found = HashMap::new();
        for line in list.lines().filter(|l| l.contains(": [")) {
            let (icon, names) = line.trim().split_once(": [").expect("icon and concepts");
            for name in names.split('"').skip(1).step_by(2) {
                assert!(
                    found.insert(name.to_string(), icon.to_string()).is_none(),
                    "{name} is listed twice"
                );
            }
        }
        found
    }

    #[test]
    fn every_concept_has_a_drawing_of_its_own_kind_and_no_product_logo() {
        let listed = listed();
        let known: HashSet<_> = DRAWINGS.iter().map(|(n, _)| *n).collect();
        for (concept, icon) in &listed {
            assert!(known.contains(icon.as_str()), "{concept} asks for {icon}");
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../rule-catalog");
        let mut seen = 0;
        for dir in ["vocabulary", "business-extensions"] {
            for file in std::fs::read_dir(root.join(dir).join("object-types")).unwrap() {
                let path = file.unwrap().path();
                if path.extension().is_some_and(|e| e == "yaml") {
                    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
                    assert!(listed.contains_key(&name), "{name} has no icon");
                    seen += 1;
                }
            }
        }
        assert!(seen > 100, "only {seen} concepts were read");
        // Cards that stand next to each other must differ.
        assert_ne!(listed["CausalHypothesis"], listed["Finding"]);
        assert_ne!(listed["Finding"], listed["EvidenceArtifact"]);
    }

    #[test]
    fn a_drawing_is_served_by_its_name_only() {
        assert!(drawing("hypothesis.svg").unwrap().starts_with("<svg xmlns="));
        assert!(drawing("empty.svg").is_some() && drawing("concept.svg").is_some());
        assert!(drawing("hypothesis").is_none());
        assert!(drawing("../hypothesis.svg").is_none());
    }
}
