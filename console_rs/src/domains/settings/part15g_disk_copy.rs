// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The software list of a virtual machine that is off or has no agent, read from a copy of its disks.
//!
//! The machine is not started and not changed. A resource group of its own gets a copy of the disks and a small
//! machine without any way in or out, which opens the copy for reading only. The group is deleted afterwards.
//! All of it happens with the sign-in of the person who approved it for this one machine.

use super::*;
use software::{lines, script, VM_API};

/// Ends the key of a machine whose disks are copied, so that the approval to run a script is not one to copy.
pub(super) const MARK: &str = "+disk";
const GROUP_API: &str = "2021-04-01";
const DEPLOYMENT: &str = "/providers/Microsoft.Resources/deployments/fdai-software-list";
const READER: &str = "/providers/Microsoft.Compute/virtualMachines/reader";
/// The first one that the region and the quota allow is taken. Each can hold four disks.
const SIZES: [&str; 5] = ["Standard_D2s_v5", "Standard_D2as_v5", "Standard_D2s_v6", "Standard_D2as_v6", "Standard_D2s_v3"];
/// Data disks that are copied together with the one of the system.
const MAX_DATA: u64 = 3;
const TEMPLATE: &str = include_str!("../../../templates/setup/software/disk-copy.json");

/// The resource group for the copy of one machine.
pub(super) fn group(path: &str, key: &str) -> Option<String> {
    Some(format!("/subscriptions/{}/resourceGroups/rg-fdai-read-{key}", path.split('/').nth(2)?))
}

fn tags() -> Value {
    json!({ "fdai:purpose": "software-list", "fdai:temporary": "true" })
}

/// The request for one part of the list. `left` is the number of disks that were not copied.
fn body(windows: bool, page: usize, left: u64) -> Value {
    let mut script = if windows { vec![format!("$page = {page}")] } else { vec![format!("PAGE={page}")] };
    if page == 1 {
        script.push(if windows { format!("$left = {left}") } else { format!("LEFT={left}") });
    }
    script.extend(match (windows, page) {
        (true, 1) => lines(&[script!("list.ps1"), script!("list-disk.ps1"), script!("list-machine.ps1"), script!("page.ps1")]),
        (true, _) => lines(&[script!("page.ps1")]),
        (false, 1) => lines(&[script!("list.sh"), script!("list-disk.sh"), script!("page.sh")]),
        (false, _) => lines(&[script!("page.sh")]),
    });
    json!({ "commandId": if windows { "RunPowerShellScript" } else { "RunShellScript" }, "script": script })
}

fn deployment(path: &str, windows: bool, data: u64, size: &str) -> Value {
    json!({ "properties": {
        "mode": "Incremental", "template": serde_json::from_str::<Value>(TEMPLATE).unwrap_or_default(),
        "parameters": { "vm": { "value": path }, "windows": { "value": windows }, "data": { "value": data }, "size": { "value": size } }
    } })
}

pub(super) fn bodies() -> Value {
    json!({
        "linux": [body(false, 1, 0), body(false, 2, 0)], "windows": [body(true, 1, 0), body(true, 2, 0)],
        "deployment": deployment("", false, 0, SIZES[0]), "sizes": SIZES, "most": MAX_DATA, "tags": tags(),
        "group_version": GROUP_API, "deployment_path": DEPLOYMENT, "reader_path": READER
    })
}

/// The whole address of an allowed request. Only the group that is named after a machine of the plan can be made
/// or deleted, and only the template and the scripts of this program can run in it.
pub(super) fn allowed(targets: &[Value], method: &str, path: &str, query: &str, sent: &Value) -> Option<String> {
    let (target, rest) = targets.iter().find_map(|t| Some((t, path.strip_prefix(t["copy"].as_str()?)?)))?;
    let windows = target["os"] == "windows";
    let fits = query.is_empty()
        && match (method, rest) {
            ("GET" | "DELETE", "") | ("GET", DEPLOYMENT) => true,
            ("PUT", "") => *sent == json!({ "location": target["region"], "tags": tags() }),
            ("PUT", DEPLOYMENT) => {
                let of = |name: &str| &sent["properties"]["parameters"][name]["value"];
                let data = of("data").as_u64().filter(|data| *data <= MAX_DATA)?;
                let size = SIZES.into_iter().find(|size| of("size") == size)?;
                *sent == deployment(target["path"].as_str()?, windows, data, size)
            }
            ("POST", _) if rest.strip_prefix(READER) == Some("/runCommand") => {
                let number = |line: &Value| line.as_str()?.rsplit(['=', ' ']).next()?.parse::<usize>().ok();
                let page = number(&sent["script"][0]).filter(|page| (1..=software::MAX_PAGES).contains(page))?;
                let left = if page == 1 { number(&sent["script"][1]).filter(|left| *left <= 100)? } else { 0 };
                *sent == body(windows, page, left as u64)
            }
            _ => false,
        };
    fits.then(|| format!("{path}?api-version={}", if rest.starts_with(READER) { VM_API } else { GROUP_API }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VM: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-1";
    const KEY: &str = "0123456789abcdef";

    fn plan() -> Vec<Value> {
        vec![json!({ "path": VM, "kind": "vm", "os": "linux", "key": KEY, "region": "swedencentral", "copy": group(VM, KEY) })]
    }

    #[test]
    fn only_the_group_of_the_machine_is_made_and_deleted_and_only_with_the_own_template() {
        let own = group(VM, KEY).unwrap();
        assert_eq!(own, "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-fdai-read-0123456789abcdef");
        let ask = |method: &str, path: &str, sent: &Value| allowed(&plan(), method, path, "", sent);
        let made = json!({ "location": "swedencentral", "tags": tags() });
        assert!(ask("PUT", &own, &made).is_some() && ask("DELETE", &own, &Value::Null).is_some() && ask("GET", &own, &Value::Null).is_some());
        assert!(ask("PUT", &own, &json!({ "location": "swedencentral" })).is_none());
        for other in ["/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg", VM, &format!("{own}0"), &format!("{own}/providers/Microsoft.Compute/disks/disk-0")] {
            assert!(ask("DELETE", other, &Value::Null).is_none(), "{other}");
        }
        let at = format!("{own}{DEPLOYMENT}");
        assert!(ask("PUT", &at, &deployment(VM, false, 2, "Standard_D2s_v5")).is_some());
        let mut open = deployment(VM, false, 0, "Standard_D2s_v5");
        open["properties"]["template"]["resources"][2]["properties"]["securityRules"] = json!([]);
        for wrong in [open, deployment(&VM.replace("vm-1", "vm-2"), false, 0, "Standard_D2s_v5"), deployment(VM, true, 0, "Standard_D2s_v5"), deployment(VM, false, 4, "Standard_D2s_v5"), deployment(VM, false, 0, "Standard_E96s_v5")] {
            assert!(ask("PUT", &at, &wrong).is_none());
        }
    }

    #[test]
    fn only_the_reading_script_runs_in_the_disposable_machine() {
        let run = format!("{}{READER}/runCommand", group(VM, KEY).unwrap());
        let post = |sent: &Value| allowed(&plan(), "POST", &run, "", sent);
        assert!(post(&body(false, 1, 2)).is_some_and(|url| url.ends_with("/reader/runCommand?api-version=2024-07-01")));
        assert!(post(&body(false, 9, 0)).is_some());
        let mut other = body(false, 1, 0);
        other["script"][4] = json!("cat /run/fdai-disk/etc/shadow");
        assert!(post(&other).is_none() && post(&body(true, 1, 0)).is_none() && post(&body(false, 401, 0)).is_none());
        // The disks of the machine are opened for reading only, and nothing on them can start.
        let (linux, windows) = (body(false, 1, 0).to_string(), body(true, 1, 0).to_string());
        assert!(linux.contains("blockdev --setro") && linux.contains("ro,nosuid,nodev,noexec") && windows.contains("-IsReadOnly $true"));
    }

    #[test]
    fn the_disposable_machine_has_no_way_in_or_out_and_no_rights() {
        let template: Value = serde_json::from_str(TEMPLATE).unwrap();
        let resources = template["resources"].as_array().unwrap();
        let of = |kind: &str| resources.iter().find(|r| r["type"] == kind).unwrap();
        let rules = of("Microsoft.Network/networkSecurityGroups")["properties"]["securityRules"].as_array().unwrap();
        for direction in ["Inbound", "Outbound"] {
            assert!(rules.iter().any(|r| r["properties"]["direction"] == direction && r["properties"]["destinationAddressPrefix"] == "*" && r["properties"]["access"] == "Deny"));
        }
        assert!(rules.iter().all(|r| r["properties"]["access"] == "Deny"));
        for kind in ["Microsoft.Compute/snapshots", "Microsoft.Compute/disks"] {
            assert_eq!((&of(kind)["properties"]["networkAccessPolicy"], &of(kind)["properties"]["publicNetworkAccess"]), (&json!("DenyAll"), &json!("Disabled")));
        }
        assert!(of("Microsoft.Compute/virtualMachines")["identity"].is_null());
        assert!(!TEMPLATE.contains("publicIPAddress") && !TEMPLATE.contains("extensions"));
    }
}
