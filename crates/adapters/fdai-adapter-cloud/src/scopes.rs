// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The two ways to name what a token is for.

/// The resource a scope names. Managed identities and the Azure CLI are asked for a resource and refuse the
/// scope form (`<resource>/.default`); the workload identity request adds that ending itself.
pub(crate) fn resource_of_scope(scope: &str) -> &str {
    scope.trim().strip_suffix("/.default").unwrap_or(scope.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_is_asked_for_by_its_resource() {
        for (scope, resource) in [
            ("https://api.loganalytics.io/.default", "https://api.loganalytics.io"),
            ("https://management.azure.com/", "https://management.azure.com/"),
            ("https://graph.microsoft.com", "https://graph.microsoft.com"),
        ] {
            assert_eq!(resource_of_scope(scope), resource);
        }
    }
}
