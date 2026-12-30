// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Finds the resources of the rule index by type.

use super::catalog_documents::{
    compute_resource_canon_mask, GovernanceOntologyIndex, ObservedOntologyResource,
};
use std::collections::HashMap;

impl GovernanceOntologyIndex {
    /// The resources whose type passes `test`, which gets the type and its mask. Rules ask this
    /// thousands of times, so the test runs once for each type instead of each resource.
    pub(super) fn of_types(
        &self,
        test: impl Fn(&str, u64) -> bool,
    ) -> impl Iterator<Item = (usize, &ObservedOntologyResource)> {
        let (types, type_of) = self.type_index.get_or_init(|| {
            let mut types: Vec<(String, u64)> = Vec::new();
            let mut positions: HashMap<&str, usize> = HashMap::new();
            let type_of = self.resources.iter().map(|res| {
                let low = res.resource_type_low.as_str();
                *positions.entry(low).or_insert_with(|| {
                    types.push((low.to_string(), compute_resource_canon_mask(low)));
                    types.len() - 1
                })
            });
            let type_of = type_of.collect();
            (types, type_of)
        });
        let passes: Vec<bool> = types.iter().map(|(low, mask)| test(low, *mask)).collect();
        let resources = if passes.contains(&true) { &self.resources[..] } else { &[] };
        resources.iter().enumerate().filter(move |(i, _)| passes[type_of[*i]])
    }
}
