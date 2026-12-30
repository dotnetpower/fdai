// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Names for a list of resources, so that two resources with the same name stay two entries.

use std::collections::{HashMap, HashSet};

/// One resource of a list: its id, the name to show, and what the list prints next to the name.
pub struct NamedResource<'a> {
    pub id: &'a str,
    pub name: String,
    pub beside: String,
}

/// One label per entry. A name that is alone in the list stays as it is. When different resources
/// would print the same text, each gets the least that tells them apart: the resource it belongs to,
/// then the resource group, then the subscription, then its whole id.
pub fn distinct_resource_labels(entries: &[NamedResource<'_>]) -> Vec<String> {
    let mut detail = vec![0_u8; entries.len()];
    loop {
        let labels: Vec<String> = entries.iter().zip(&detail).map(|(e, d)| label(e, *d)).collect();
        let mut ids: HashMap<(String, &str), HashSet<String>> = HashMap::new();
        for (entry, text) in entries.iter().zip(&labels) {
            ids.entry((text.to_ascii_lowercase(), entry.beside.as_str()))
                .or_default()
                .insert(entry.id.to_ascii_lowercase());
        }
        let mut changed = false;
        for ((entry, text), d) in entries.iter().zip(&labels).zip(&mut detail) {
            let same = ids.get(&(text.to_ascii_lowercase(), entry.beside.as_str())).map_or(0, HashSet::len);
            if same > 1 && *d < 4 {
                *d += 1;
                changed = true;
            }
        }
        if !changed {
            return labels;
        }
    }
}

fn label(entry: &NamedResource<'_>, detail: u8) -> String {
    let path: Vec<&str> = entry.id.split('/').filter(|s| !s.is_empty()).collect();
    let after = |key: &str| {
        path.iter().position(|s| s.eq_ignore_ascii_case(key)).and_then(|at| path.get(at + 1)).copied()
    };
    // `…/providers/ns/privateendpoints/pe-a/privatednszonegroups/zg` is the part `zg` of `pe-a`.
    let parent = path
        .iter()
        .rposition(|s| s.eq_ignore_ascii_case("providers"))
        .filter(|at| path.len() >= at + 6)
        .map(|_| path[path.len() - 3]);
    let name = match parent {
        Some(parent) if detail >= 1 => format!("{parent}/{}", entry.name),
        _ => entry.name.clone(),
    };
    // A resource group is not told apart by its own name.
    let group = after("resource-group")
        .or_else(|| after("resourceGroups"))
        .filter(|g| path.last() != Some(g));
    let subscription = after("subscriptions").or_else(|| path.first().and_then(|s| s.strip_prefix("scope-")));
    match (detail, group, subscription) {
        (0 | 1, _, _) => name,
        (2, Some(group), _) => format!("{name} ({group})"),
        (2, None, _) => name,
        (3, Some(group), Some(sub)) => format!("{name} ({group}, {})", short(sub)),
        (3, None, Some(sub)) => format!("{name} ({})", short(sub)),
        _ => format!("{name} ({})", entry.id),
    }
}

fn short(subscription: &str) -> String {
    let head: String = subscription.chars().take(8).collect();
    if head.len() < subscription.len() { format!("{head}…") } else { head }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(rows: &[(&str, &str, &str)]) -> Vec<String> {
        let entries: Vec<NamedResource<'_>> = rows
            .iter()
            .map(|(id, name, beside)| NamedResource { id, name: (*name).to_string(), beside: (*beside).to_string() })
            .collect();
        distinct_resource_labels(&entries)
    }

    #[test]
    fn a_name_says_only_what_is_needed_to_tell_it_apart() {
        let vm = |scope: &str, group: &str, name: &str| format!("scope-{scope}/resource-group/{group}/providers/microsoft.compute/virtualmachines/{name}");
        let (a, b, c, other) = (vm("1111111111", "rg-a", "vm-1"), vm("1111111111", "rg-b", "VM-1"), vm("2222222222", "rg-a", "vm-1"), vm("1111111111", "rg-a", "vm-2"));
        // Alone, or listed twice: the plain name.
        assert_eq!(labels(&[(&a, "vm-1", ""), (&other, "vm-2", ""), (&a, "vm-1", "")]), ["vm-1", "vm-2", "vm-1"]);
        // The list already prints the group next to the name.
        assert_eq!(labels(&[(&a, "vm-1", "rg-a"), (&b, "VM-1", "rg-b")]), ["vm-1", "VM-1"]);
        assert_eq!(labels(&[(&a, "vm-1", ""), (&b, "VM-1", ""), (&other, "vm-2", "")]), ["vm-1 (rg-a)", "VM-1 (rg-b)", "vm-2"]);
        // Same group name in two subscriptions.
        assert_eq!(labels(&[(&a, "vm-1", "rg-a"), (&c, "vm-1", "rg-a")]), ["vm-1 (rg-a, 11111111…)", "vm-1 (rg-a, 22222222…)"]);
    }

    #[test]
    fn a_part_is_named_with_the_resource_it_belongs_to_and_an_id_is_the_last_resort() {
        let zone = |parent: &str| format!("scope/resource-group/rg/providers/microsoft.network/privateendpoints/{parent}/privatednszonegroups/zg");
        assert_eq!(labels(&[(&zone("pe-a"), "zg", "rg"), (&zone("pe-b"), "zg", "rg")]), ["pe-a/zg", "pe-b/zg"]);
        assert_eq!(labels(&[("doc-1", "guide", ""), ("doc-2", "guide", "")]), ["guide (doc-1)", "guide (doc-2)"]);
        let groups = labels(&[("scope-aaaaaaaa1/resource-group/rg-a", "rg-a", ""), ("scope-bbbbbbbb1/resource-group/rg-a", "rg-a", "")]);
        assert_eq!(groups, ["rg-a (aaaaaaaa…)", "rg-a (bbbbbbbb…)"]);
        let types = ["scope-1/resource-group/rg/providers/a/disks/x", "scope-1/resource-group/rg/providers/a/snapshots/x"];
        let shown = labels(&[(types[0], "x", ""), (types[1], "x", "")]);
        assert_eq!(shown[0], format!("x ({})", types[0]));
        assert_ne!(shown[0], shown[1]);
    }
}
