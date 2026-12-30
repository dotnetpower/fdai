// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which Azure role the signed-in principal holds on each subscription, read-only.
//!
//! Azure lists assignments above, on, and below a subscription. Only the first two apply to the
//! whole subscription, so a role granted on one resource is never reported as its role.
#![deny(clippy::all)]

use super::part7_azure_scope::{builtin_azure_role_name, normalize_subscription_id, run_az_json};
use super::*;
use futures_util::stream::{FuturesUnordered, StreamExt};
use std::collections::BTreeMap;

const AZ_PRINCIPAL_TIMEOUT: Duration = Duration::from_secs(6);
const AZ_ROLE_TIMEOUT: Duration = Duration::from_secs(8);
const AZ_ROLE_TOTAL_BUDGET: Duration = Duration::from_secs(20);
const MAX_ROLE_LOOKUPS: usize = 64;
const MAX_ROLE_NAME_CHARS: usize = 64;
const MAX_ASSIGNEE_CHARS: usize = 256;

static AZURE_ROLE_DEF_CACHE: OnceLock<tokio::sync::RwLock<BTreeMap<String, String>>> =
    OnceLock::new();

/// Privilege of the signed-in principal on one subscription, ordered weakest first.
///
/// `Other` covers custom and specialised built-in roles whose reach the Console cannot rank;
/// it is reported as-is and never treated as insufficient on a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AzureScopeRoleLevel {
    None,
    Reader,
    Other,
    Contributor,
    Owner,
}

impl AzureScopeRoleLevel {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Reader => "reader",
            Self::Other => "other",
            Self::Contributor => "contributor",
            Self::Owner => "owner",
        }
    }

    /// Stable reason a measured level blocks observation onboarding, or `None` when it is sufficient.
    ///
    /// Least-privilege `Reader` (including custom `* Reader` roles such as `FDAI Reader v1`)
    /// is sufficient for read-only discovery and diagnostics onboarding; write/remediation
    /// capability is tracked separately via `remediation_capability()`.
    pub(super) fn insufficient_reason(self) -> Option<&'static str> {
        match self {
            Self::None => Some("no_role_assignment"),
            Self::Reader | Self::Other | Self::Contributor | Self::Owner => None,
        }
    }

    pub(super) fn remediation_capability(self) -> &'static str {
        match self {
            Self::Owner | Self::Contributor => "write-capable",
            Self::Reader => "read-only",
            Self::Other => "custom",
            Self::None => "none",
        }
    }
}

/// Outcome of one subscription's role lookup. A failed lookup is never turned into a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AzureRoleLookup {
    Measured {
        level: AzureScopeRoleLevel,
        role: Option<String>,
        /// The role is granted on resource groups only, not on the whole subscription.
        resource_groups_only: bool,
    },
    NotMeasured(&'static str),
}

/// Where one role assignment applies, relative to the subscription it was listed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AssignmentReach {
    /// On the subscription, or inherited from a management group or the root scope.
    Subscription,
    ResourceGroup,
    /// On a single resource: says nothing about access to the subscription.
    Resource,
}

pub(super) fn assignment_reach(scope: &str) -> AssignmentReach {
    let segments: Vec<&str> = scope.split('/').filter(|part| !part.is_empty()).collect();
    match segments.as_slice() {
        [root, rest @ ..] if root.eq_ignore_ascii_case("subscriptions") => match rest {
            [] | [_] => AssignmentReach::Subscription,
            [_, kind, _] if kind.eq_ignore_ascii_case("resourceGroups") => {
                AssignmentReach::ResourceGroup
            }
            _ => AssignmentReach::Resource,
        },
        _ => AssignmentReach::Subscription,
    }
}

/// One listed assignment. `role` is `None` when its role definition could not be read.
pub(super) struct ListedAssignment {
    pub(super) reach: AssignmentReach,
    pub(super) role: Option<String>,
}

/// Reduces listed assignments to the role that applies to the whole subscription, or else to one
/// granted on resource groups. An unreadable role is never turned into "no role assigned".
pub(super) fn reduce_assignments(assignments: &[ListedAssignment]) -> AzureRoleLookup {
    let names = |reach| {
        assignments
            .iter()
            .filter(move |a| a.reach == reach)
            .filter_map(|a| a.role.as_deref())
    };
    let unreadable = assignments
        .iter()
        .any(|a| a.role.is_none() && a.reach != AssignmentReach::Resource);
    let whole = classify_role_names(names(AssignmentReach::Subscription));
    let covers_nothing = matches!(
        whole,
        AzureRoleLookup::Measured {
            level: AzureScopeRoleLevel::None,
            ..
        }
    );
    if !covers_nothing {
        return whole;
    }
    if unreadable {
        return AzureRoleLookup::NotMeasured("azure_role_definition_unreadable");
    }
    limit_to_resource_groups(classify_role_names(names(AssignmentReach::ResourceGroup)))
}

/// Marks a role found on resource groups; "no role" stays unmarked.
pub(super) fn limit_to_resource_groups(lookup: AzureRoleLookup) -> AzureRoleLookup {
    match lookup {
        AzureRoleLookup::Measured { level, role, .. } => AzureRoleLookup::Measured {
            level,
            resource_groups_only: role.is_some(),
            role,
        },
        other => other,
    }
}

/// Reduces the role-definition names assigned on one subscription to the strongest level.
///
/// `Owner`, `Contributor`, and `Reader` are matched exactly; any other name ending in
/// ` Reader` and the versioned `FDAI Reader v<N>` roles are read-only too. `AcrPull` only pulls
/// registry images, so it is reported only when no other role is assigned and never hides one.
/// Ties keep the alphabetically first name so the result is stable.
pub(super) fn classify_role_names<'a>(names: impl IntoIterator<Item = &'a str>) -> AzureRoleLookup {
    let mut best_level = AzureScopeRoleLevel::None;
    let mut best_role: Option<String> = None;
    let mut has_registry_pull = false;
    for raw in names {
        let name = raw.trim();
        if name.is_empty() || has_control_chars(name) {
            continue;
        }
        if name.eq_ignore_ascii_case("AcrPull") {
            has_registry_pull = true;
            continue;
        }
        let (level, label) = if name.eq_ignore_ascii_case("Owner") {
            (AzureScopeRoleLevel::Owner, String::from("Owner"))
        } else if name.eq_ignore_ascii_case("Contributor") {
            (
                AzureScopeRoleLevel::Contributor,
                String::from("Contributor"),
            )
        } else if name.eq_ignore_ascii_case("Reader") {
            (AzureScopeRoleLevel::Reader, String::from("Reader"))
        } else {
            let label: String = name.chars().take(MAX_ROLE_NAME_CHARS).collect();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(" reader") || is_versioned_fdai_reader(&lower) {
                (AzureScopeRoleLevel::Reader, label)
            } else {
                (AzureScopeRoleLevel::Other, label)
            }
        };
        let replaces = level > best_level
            || (level == best_level && best_role.as_ref().is_none_or(|current| label < *current));
        if replaces {
            best_level = level;
            best_role = Some(label);
        }
    }
    if best_role.is_none() && has_registry_pull {
        best_level = AzureScopeRoleLevel::Other;
        best_role = Some(String::from("AcrPull"));
    }
    AzureRoleLookup::Measured {
        level: best_level,
        role: best_role,
        resource_groups_only: false,
    }
}

/// `FDAI Reader v1`, optionally with an environment suffix; expects a lowercased name.
fn is_versioned_fdai_reader(lower: &str) -> bool {
    lower
        .strip_prefix("fdai reader v")
        .is_some_and(|version| version.starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether `value` is safe to pass as the single `--assignee` argument: a bounded sign-in name
/// or application id that cannot be read as another CLI option.
pub(super) fn is_safe_assignee(value: &str) -> bool {
    let count = value.chars().count();
    count > 0
        && count <= MAX_ASSIGNEE_CHARS
        && value.chars().next().is_some_and(char::is_alphanumeric)
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '@' | '.' | '_' | '-' | '#'))
}

/// Resolves the principal behind the server's Azure CLI session: the directory object id when
/// Microsoft Graph answers, otherwise the account's sign-in name or application id.
async fn resolve_signed_in_principal() -> Result<String, &'static str> {
    if let Ok(Value::String(object_id)) = run_az_json(
        &[
            "ad",
            "signed-in-user",
            "show",
            "--query",
            "id",
            "--only-show-errors",
            "-o",
            "json",
        ],
        AZ_PRINCIPAL_TIMEOUT,
    )
    .await
    {
        // Object ids share the subscription id's GUID shape, so the same strict check applies.
        if let Some(object_id) = normalize_subscription_id(&object_id) {
            return Ok(object_id);
        }
    }
    match run_az_json(
        &[
            "account",
            "show",
            "--query",
            "user.name",
            "--only-show-errors",
            "-o",
            "json",
        ],
        AZ_PRINCIPAL_TIMEOUT,
    )
    .await
    {
        Ok(Value::String(name)) if is_safe_assignee(name.trim()) => Ok(name.trim().to_string()),
        Ok(_) => Err("azure_principal_unresolved"),
        Err(reason) => Err(reason),
    }
}

/// Looks up the signed-in principal's subscription-level role for each id, read-only.
///
/// Each call has its own deadline and the whole batch shares one budget. A subscription whose
/// lookup fails, times out, or exceeds the batch limit is reported as not measured.
pub(super) async fn lookup_subscription_roles(
    subscription_ids: &[String],
) -> BTreeMap<String, AzureRoleLookup> {
    let mut out: BTreeMap<String, AzureRoleLookup> = BTreeMap::new();
    if subscription_ids.is_empty() {
        return out;
    }
    let principal = match resolve_signed_in_principal().await {
        Ok(principal) => principal,
        Err(reason) => {
            for id in subscription_ids {
                out.insert(id.clone(), AzureRoleLookup::NotMeasured(reason));
            }
            return out;
        }
    };
    let measured_count = subscription_ids.len().min(MAX_ROLE_LOOKUPS);
    let (measured_ids, skipped_ids) = subscription_ids.split_at(measured_count);
    for id in skipped_ids {
        out.insert(
            id.clone(),
            AzureRoleLookup::NotMeasured("role_lookup_limit"),
        );
    }
    let principal = principal.as_str();
    let mut pending: FuturesUnordered<_> = measured_ids
        .iter()
        .map(|id| async move {
            let result = run_az_json(
                &[
                    "role",
                    "assignment",
                    "list",
                    "--assignee",
                    principal,
                    "--subscription",
                    id.as_str(),
                    "--all",
                    "--include-groups",
                    "--query",
                    "[].{role:roleDefinitionName,scope:scope}",
                    "--only-show-errors",
                    "-o",
                    "json",
                ],
                AZ_ROLE_TIMEOUT,
            )
            .await;
            let lookup = match result {
                Ok(Value::Array(rows)) => {
                    let text =
                        |row: &Value, key| row.get(key).and_then(Value::as_str).map(str::to_string);
                    let assignments: Vec<ListedAssignment> = rows
                        .iter()
                        .map(|row| ListedAssignment {
                            reach: assignment_reach(&text(row, "scope").unwrap_or_default()),
                            role: text(row, "role").filter(|name| !name.trim().is_empty()),
                        })
                        .collect();
                    reduce_assignments(&assignments)
                }
                Ok(_) => AzureRoleLookup::NotMeasured("azure_cli_output_invalid"),
                Err(reason) => AzureRoleLookup::NotMeasured(reason),
            };
            (id.clone(), lookup)
        })
        .collect();
    let deadline = tokio::time::Instant::now() + AZ_ROLE_TOTAL_BUDGET;
    while let Ok(Some((id, lookup))) = tokio::time::timeout_at(deadline, pending.next()).await {
        out.insert(id, lookup);
    }
    // Dropping the unfinished lookups kills their child processes (`kill_on_drop`).
    drop(pending);
    for id in measured_ids {
        out.entry(id.clone())
            .or_insert(AzureRoleLookup::NotMeasured("azure_cli_timeout"));
    }
    out
}

async fn resolve_role_definition_name_via_arm(
    adapter: &'static fdai_adapter_cloud::KeylessAzureAdapter,
    bearer: &str,
    role_def_id: &str,
) -> Option<String> {
    if let Some(builtin) = builtin_azure_role_name(role_def_id) {
        return Some(builtin.to_string());
    }
    let clean_path = role_def_id.trim();
    if !clean_path.starts_with('/') || clean_path.contains("..") || clean_path.contains('?') {
        return None;
    }
    let cache = AZURE_ROLE_DEF_CACHE.get_or_init(|| tokio::sync::RwLock::new(BTreeMap::new()));
    if let Some(cached) = cache.read().await.get(clean_path).cloned() {
        return Some(cached);
    }
    let path = format!("{clean_path}?api-version=2022-04-01");
    let obj = adapter
        .arm_get_object_with_bearer(&path, bearer)
        .await
        .ok()?;
    let role_name = obj
        .pointer("/properties/roleName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !has_control_chars(s))?
        .chars()
        .take(MAX_ROLE_NAME_CHARS)
        .collect::<String>();
    let mut guard = cache.write().await;
    if guard.len() < 256 {
        guard.insert(clean_path.to_string(), role_name.clone());
    }
    Some(role_name)
}

pub(super) async fn lookup_subscription_roles_via_arm(
    adapter: &'static fdai_adapter_cloud::KeylessAzureAdapter,
    bearer: &str,
    oid: &str,
    subscription_ids: &[String],
) -> BTreeMap<String, AzureRoleLookup> {
    let mut out = BTreeMap::new();
    let measured_ids = &subscription_ids[..subscription_ids.len().min(MAX_ROLE_LOOKUPS)];
    let mut pending: FuturesUnordered<_> = measured_ids
        .iter()
        .map(|id| {
            let sub_id = id.clone();
            let bearer = bearer.to_string();
            let oid = oid.to_string();
            async move {
                let path = format!(
                    "/subscriptions/{sub_id}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01&$filter=assignedTo('{oid}')"
                );
                let lookup = match timeout(
                    AZ_ROLE_TIMEOUT,
                    adapter.arm_get_paginated_with_bearer(&path, &bearer, 4),
                )
                .await
                {
                    Ok(Ok(rows)) => {
                        let mut assignments: Vec<ListedAssignment> = Vec::new();
                        for row in &rows {
                            let text = |path| row.pointer(path).and_then(Value::as_str);
                            let reach =
                                assignment_reach(text("/properties/scope").unwrap_or_default());
                            if reach == AssignmentReach::Resource {
                                continue;
                            }
                            let role = match text("/properties/roleDefinitionId") {
                                Some(def_id) => {
                                    resolve_role_definition_name_via_arm(adapter, &bearer, def_id)
                                        .await
                                }
                                None => None,
                            };
                            assignments.push(ListedAssignment { reach, role });
                        }
                        reduce_assignments(&assignments)
                    }
                    Ok(Err(_)) => AzureRoleLookup::NotMeasured("azure_arm_role_lookup_failed"),
                    Err(_) => AzureRoleLookup::NotMeasured("azure_cli_timeout"),
                };
                (sub_id, lookup)
            }
        })
        .collect();
    let deadline = tokio::time::Instant::now() + AZ_ROLE_TOTAL_BUDGET;
    while let Ok(Some((id, lookup))) = tokio::time::timeout_at(deadline, pending.next()).await {
        out.insert(id, lookup);
    }
    drop(pending);
    for id in measured_ids {
        out.entry(id.clone())
            .or_insert(AzureRoleLookup::NotMeasured("azure_cli_timeout"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_names_reduce_to_the_strongest_level_without_guessing() {
        let measured = |level, role: Option<&str>| AzureRoleLookup::Measured {
            level,
            role: role.map(str::to_string),
            resource_groups_only: false,
        };
        assert_eq!(
            classify_role_names(["Reader", "owner", "Contributor"]),
            measured(AzureScopeRoleLevel::Owner, Some("Owner"))
        );
        assert_eq!(
            classify_role_names(["Reader", "Contributor"]),
            measured(AzureScopeRoleLevel::Contributor, Some("Contributor"))
        );
        assert_eq!(
            classify_role_names(["Monitoring Reader", "Reader"]),
            measured(AzureScopeRoleLevel::Reader, Some("Monitoring Reader"))
        );
        assert_eq!(
            classify_role_names(["Reader"]),
            measured(AzureScopeRoleLevel::Reader, Some("Reader"))
        );
        assert_eq!(
            classify_role_names(["Reader", "User Access Administrator"]),
            measured(
                AzureScopeRoleLevel::Other,
                Some("User Access Administrator")
            )
        );
        assert_eq!(
            classify_role_names(["", "  ", "bad\u{0007}name"]),
            measured(AzureScopeRoleLevel::None, None)
        );
        assert_eq!(
            classify_role_names([]),
            measured(AzureScopeRoleLevel::None, None)
        );
        let long = "x".repeat(MAX_ROLE_NAME_CHARS + 20);
        match classify_role_names([long.as_str()]) {
            AzureRoleLookup::Measured { level, role, .. } => {
                assert_eq!(level, AzureScopeRoleLevel::Other);
                assert_eq!(role.map(|r| r.chars().count()), Some(MAX_ROLE_NAME_CHARS));
            }
            AzureRoleLookup::NotMeasured(_) => panic!("a role list is always measured"),
        }
        assert_eq!(AzureScopeRoleLevel::Reader.insufficient_reason(), None);
        assert_eq!(
            AzureScopeRoleLevel::Reader.remediation_capability(),
            "read-only"
        );
        assert_eq!(
            AzureScopeRoleLevel::None.insufficient_reason(),
            Some("no_role_assignment")
        );
        for level in [
            AzureScopeRoleLevel::Reader,
            AzureScopeRoleLevel::Other,
            AzureScopeRoleLevel::Contributor,
            AzureScopeRoleLevel::Owner,
        ] {
            assert_eq!(level.insufficient_reason(), None);
        }
    }

    #[test]
    fn versioned_fdai_reader_is_a_reader_and_not_hidden_by_registry_pull() {
        use AzureScopeRoleLevel::{Other, Reader};
        let cases: [(&[&str], AzureScopeRoleLevel, &str); 9] = [
            (&["AcrPull", "FDAI Reader v1"], Reader, "FDAI Reader v1"),
            (&["FDAI Reader v1", "AcrPull"], Reader, "FDAI Reader v1"),
            (&["fdai reader V2 prod"], Reader, "fdai reader V2 prod"),
            (&["AcrPull", "Reader"], Reader, "Reader"),
            (&["AcrPull"], Other, "AcrPull"),
            (&["AcrPull", "Custom"], Other, "Custom"),
            (&["Reader and Data Access"], Other, "Reader and Data Access"),
            (&["FDAI Reader vNext"], Other, "FDAI Reader vNext"),
            // A role the Console cannot rank still outranks a reader role.
            (
                &["FDAI Reader v1", "FDAI Operator v1"],
                Other,
                "FDAI Operator v1",
            ),
        ];
        for (names, level, role) in cases {
            let role = Some(role.to_string());
            let expected = AzureRoleLookup::Measured {
                level,
                role,
                resource_groups_only: false,
            };
            assert_eq!(classify_role_names(names.iter().copied()), expected);
        }
    }

    #[test]
    fn assignee_argument_cannot_be_read_as_a_cli_option() {
        for good in [
            "user@example.com",
            "00000000-0000-0000-0000-00000000000a",
            "user_name#EXT#@example.com",
        ] {
            assert!(is_safe_assignee(good), "{good}");
        }
        let long = "a".repeat(MAX_ASSIGNEE_CHARS + 1);
        for bad in [
            "",
            "--help",
            "-o",
            "user name@example.com",
            "user;rm@example.com",
            "a\nb",
            long.as_str(),
        ] {
            assert!(!is_safe_assignee(bad), "{bad}");
        }
    }

    #[test]
    fn assignment_reach_separates_the_subscription_from_what_is_below_it() {
        const SUB: &str = "/subscriptions/00000000-0000-0000-0000-00000000000a";
        for (suffix, reach) in [
            ("", AssignmentReach::Subscription),
            ("/", AssignmentReach::Subscription),
            ("/resourceGroups/rg-app", AssignmentReach::ResourceGroup),
            ("/resourcegroups/rg-app/", AssignmentReach::ResourceGroup),
            (
                "/resourceGroups/rg-app/providers/Microsoft.ContainerRegistry/registries/acr",
                AssignmentReach::Resource,
            ),
            (
                "/providers/Microsoft.Example/items/one",
                AssignmentReach::Resource,
            ),
        ] {
            assert_eq!(
                assignment_reach(&format!("{SUB}{suffix}")),
                reach,
                "{suffix}"
            );
        }
        for inherited in [
            "/",
            "/providers/Microsoft.Management/managementGroups/mg-example",
        ] {
            assert_eq!(assignment_reach(inherited), AssignmentReach::Subscription);
        }
    }

    #[test]
    fn only_roles_that_cover_the_subscription_are_reported_as_its_role() {
        use AssignmentReach::{Resource, ResourceGroup, Subscription};
        let reduce = |rows: &[(AssignmentReach, Option<&str>)]| {
            let listed: Vec<ListedAssignment> = rows
                .iter()
                .map(|(reach, role)| ListedAssignment {
                    reach: *reach,
                    role: role.map(str::to_string),
                })
                .collect();
            reduce_assignments(&listed)
        };
        let measured =
            |level, role: Option<&str>, resource_groups_only| AzureRoleLookup::Measured {
                level,
                role: role.map(str::to_string),
                resource_groups_only,
            };
        let reader = Some("Reader");
        let openai = Some("Cognitive Services OpenAI User");
        let unreadable = AzureRoleLookup::NotMeasured("azure_role_definition_unreadable");

        assert_eq!(
            reduce(&[
                (Resource, openai),
                (ResourceGroup, Some("Owner")),
                (Subscription, reader)
            ]),
            measured(AzureScopeRoleLevel::Reader, reader, false)
        );
        assert_eq!(
            reduce(&[(Resource, openai), (ResourceGroup, reader)]),
            measured(AzureScopeRoleLevel::Reader, reader, true)
        );
        for rows in [vec![], vec![(Resource, openai)], vec![(Resource, None)]] {
            assert_eq!(
                reduce(&rows),
                measured(AzureScopeRoleLevel::None, None, false)
            );
        }
        // An unreadable role must not become "no role" or hide behind a resource-group role.
        assert_eq!(reduce(&[(Subscription, None)]), unreadable);
        assert_eq!(
            reduce(&[(Subscription, None), (ResourceGroup, reader)]),
            unreadable
        );
        assert_eq!(
            reduce(&[(Subscription, None), (Subscription, reader)]),
            measured(AzureScopeRoleLevel::Reader, reader, false)
        );
    }
}
