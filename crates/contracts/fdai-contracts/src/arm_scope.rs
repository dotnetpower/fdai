// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The Azure path behind an id of the inventory, and the other way round.

use crate::digest::sha256_hex_raw;

/// Builds the Azure path of a resource from its inventory row. The neutral id contains a digest of
/// the subscription, so an id and a subscription that do not belong together are refused.
#[must_use]
pub fn arm_scope(neutral_id: &str, subscription_id: &str) -> Option<String> {
    let subscription = subscription_id.trim().to_ascii_lowercase();
    if subscription.len() != 36 || !subscription.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    let (scope, path) = neutral_id.split_once("/resource-group/")?;
    let digest = sha256_hex_raw(subscription.as_bytes());
    if scope.strip_prefix("scope-")? != digest.get(..16)? {
        return None;
    }
    let mut encoded = String::new();
    for segment in path.split('/') {
        if matches!(segment, "" | "." | "..") {
            return None;
        }
        encoded.push('/');
        for byte in segment.bytes() {
            if byte.is_ascii_alphanumeric() || b"-_.()~".contains(&byte) {
                encoded.push(char::from(byte));
            } else {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    Some(format!("/subscriptions/{subscription}/resourceGroups{encoded}"))
}

/// The id that the inventory and the changes use for a resource, from its Azure path.
#[must_use]
pub fn neutral_id(arm_path: &str) -> Option<String> {
    let path = arm_path.trim().to_ascii_lowercase();
    let (subscription, rest) = path.strip_prefix("/subscriptions/")?.split_once("/resourcegroups/")?;
    let neutral = format!("scope-{}/resource-group/{rest}", sha256_hex_raw(subscription.as_bytes()).get(..16)?);
    arm_scope(&neutral, subscription).map(|_| neutral)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    const SUBSCRIPTION: &str = "00000000-0000-0000-0000-000000000001";

    fn neutral(path: &str) -> String {
        let digest = sha256_hex_raw(SUBSCRIPTION.as_bytes());
        format!("scope-{}/resource-group/{path}", &digest[..16])
    }

    #[test]
    fn a_target_must_belong_to_its_subscription_and_stay_inside_it() {
        let vm = neutral("rg-app/providers/microsoft.compute/virtualmachines/vm-1");
        assert_eq!(
            arm_scope(&vm, SUBSCRIPTION).expect("scope"),
            format!(
                "/subscriptions/{SUBSCRIPTION}/resourceGroups/rg-app/providers/\
                 microsoft.compute/virtualmachines/vm-1"
            )
        );
        assert_eq!(arm_scope(&vm, "00000000-0000-0000-0000-000000000002"), None);
        let path = format!("/subscriptions/{SUBSCRIPTION}/resourceGroups/RG-app/providers/Microsoft.Compute/virtualMachines/vm-1");
        assert_eq!((neutral_id(&path), neutral_id("/subscriptions/x/resourceGroups/rg"), neutral_id(SUBSCRIPTION)), (Some(vm.clone()), None, None));
        assert_eq!(arm_scope(&vm, "../../x"), None);
        for path in ["", "rg/../other", "rg//x"] {
            assert_eq!(arm_scope(&neutral(path), SUBSCRIPTION), None);
        }
        let odd = arm_scope(&neutral("rg?api=1#x"), SUBSCRIPTION).expect("scope");
        assert!(odd.ends_with("/rg%3Fapi%3D1%23x"));
    }
}
