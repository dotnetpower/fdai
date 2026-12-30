// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The names of the subscriptions, for messages of an installation that watches several.

use fdai_contracts::digest::sha256_hex_raw;
use std::collections::BTreeMap;

/// The inventory holds one resource per subscription, stored under the hash of its ID.
pub const SUBSCRIPTIONS_SQL: &str = "SELECT id, COALESCE(properties->>'name', '') FROM ontology_resource \
    WHERE object_type = 'Resource' AND id LIKE 'scope-%' AND id NOT LIKE '%/%' \
      AND lower(COALESCE(properties->>'type', '')) = 'subscription' LIMIT 1000";

/// The subscriptions that this installation watches, by the hash that stored records use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubscriptionNames(BTreeMap<String, String>);

impl SubscriptionNames {
    #[must_use]
    pub fn from_rows(rows: &[Vec<Option<String>>]) -> Self {
        let text = |row: &[Option<String>], at: usize| row.get(at).cloned().flatten().unwrap_or_default().trim().to_string();
        Self(rows.iter().map(|row| (text(row, 0).to_ascii_lowercase(), text(row, 1))).filter(|(scope, _)| !scope.is_empty()).collect())
    }

    /// What a message says about the subscription: nothing when only one is watched, else its name. The ID
    /// stands in for a name that is not known; the hash of FDAI helps nobody and is left out.
    #[must_use]
    pub fn label(&self, subscription: &str) -> Option<String> {
        let id = subscription.trim().to_ascii_lowercase();
        if self.0.len() == 1 || id.is_empty() {
            return None;
        }
        let is_id = id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        let scope = if is_id { format!("scope-{}", &sha256_hex_raw(id.as_bytes())[..16]) } else { id.clone() };
        let name = self.0.get(&scope).filter(|name| !name.is_empty() && **name != scope);
        name.cloned().or_else(|| is_id.then_some(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00000000-0000-0000-0000-000000000001";

    fn names(rows: &[(&str, &str)]) -> SubscriptionNames {
        SubscriptionNames::from_rows(&rows.iter().map(|(a, b)| vec![Some((*a).to_string()), Some((*b).to_string())]).collect::<Vec<_>>())
    }

    #[test]
    fn the_subscription_is_named_only_when_there_are_several() {
        let scope = format!("scope-{}", &sha256_hex_raw(ID.as_bytes())[..16]);
        assert_eq!(names(&[(&scope, "Shop")]).label(ID), None);
        let several = names(&[(&scope, "Shop"), ("scope-2", "")]);
        assert_eq!(several.label(&ID.to_uppercase()).as_deref(), Some("Shop"));
        assert_eq!(several.label(&scope).as_deref(), Some("Shop"));
        assert_eq!(several.label("scope-2"), None);
        // Without an inventory nobody knows whether there are several, so the ID says it.
        assert_eq!(names(&[]).label(ID).as_deref(), Some(ID));
        assert_eq!(names(&[]).label("multi-subscription"), None);
    }
}
