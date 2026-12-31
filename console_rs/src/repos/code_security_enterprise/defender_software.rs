// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The software of virtual machines as Defender for Cloud lists it, for the machines that nobody read
//! directly. Core stores the names. They are compared here with the same lists as everything else.

use super::running_software::{keep_software_list, write, RESOURCE};
use super::*;
use base64::Engine as _;
use std::io::Write as _;

/// What Core stores: one row for each machine.
const PREFIX: &str = "azure_inventory:software:";
/// Marks the list of Defender, so that it never replaces a list that was read in the machine.
pub(super) const MARK: &str = "#defender";
/// Machines of one round, so that a first round of many machines does not hold up the images.
const PER_ROUND: usize = 100;

/// `22.04` of `ubuntu|sudo_for_linux|1.9.9-1ubuntu2.22.04.1`.
fn ubuntu_release(item: &str) -> Option<&str> {
    let tail = &item[item.rfind("ubuntu")?..];
    (0..tail.len()).find_map(|at| {
        let found = tail.get(at..at + 5).filter(|t| t.ends_with(".04") || t.ends_with(".10"))?;
        found[..2].bytes().all(|b| b.is_ascii_digit()).then_some(found)
    })
}

/// The name and version of the operating system, as `/etc/os-release` has them. Without the agent of Azure
/// the packages themselves tell the release: `3.0.2-0ubuntu0.22.04.1`.
fn system_of(name: &str, version: &str, offer: &str, items: &[&str]) -> (String, String) {
    const KNOWN: [(&str, &str); 10] = [("rocky", "rocky"), ("almalinux", "almalinux"), ("suse", "sles"), ("ubuntu", "ubuntu"), ("debian", "debian"), ("red hat", "rhel"), ("rhel", "rhel"), ("azure linux", "azurelinux"), ("azurelinux", "azurelinux"), ("mariner", "mariner")];
    let known = |text: &str| KNOWN.iter().find(|(word, _)| text.to_ascii_lowercase().contains(word)).map(|(_, id)| *id);
    let vendor = || {
        let vendors: Vec<&str> = items.iter().filter_map(|item| known(&item.split('|').next()?.replace('_', " "))).collect();
        ["ubuntu", "debian", "rhel", "rocky", "almalinux", "sles", "azurelinux", "mariner"].into_iter().max_by_key(|id| vendors.iter().filter(|v| *v == id).count()).filter(|id| vendors.contains(id))
    };
    let Some(id) = known(name).or_else(|| known(offer)).or_else(vendor) else { return (name.to_ascii_lowercase(), version.to_owned()) };
    if !version.is_empty() || id != "ubuntu" {
        return (id.to_owned(), version.to_owned());
    }
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for found in items.iter().filter_map(|item| ubuntu_release(item)) {
        *seen.entry(found).or_default() += 1;
    }
    (id.to_owned(), seen.into_iter().max_by_key(|(_, n)| *n).map(|(release, _)| release.to_owned()).unwrap_or_default())
}

/// The list in the form that the isolated reader takes.
fn listing(system: &str, name: &str, version: &str, offer: &str, items: &[&str], cut: bool) -> String {
    let plain = |text: &str| text.chars().filter(|c| !c.is_control()).collect::<String>();
    let windows = system.contains("windows") || name.to_ascii_lowercase().contains("windows");
    let (id, release) = if windows { (String::from("windows"), String::new()) } else { system_of(name, version, offer, items) };
    let mut text = format!("v\t1\nos\t{}\t{}\t{}/x64\t{}\n", plain(&id), plain(&release), if windows { "windows" } else { "linux" }, plain(name));
    for item in items {
        text.push_str(&format!("tvm\t{}\n", plain(item)));
    }
    text.push_str("cut\tnames_from_defender\n");
    if cut {
        text.push_str("cut\tpart_of_the_list\n");
    }
    text + "end\n"
}

fn pack(text: &str) -> Option<String> {
    let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packer.write_all(text.as_bytes()).ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(packer.finish().ok()?))
}

/// Compares what is new or changed, and forgets machines that Defender no longer reports.
pub(super) async fn take(db: &DbHandle, repo_root: &Path) {
    let gone = format!(
        "SELECT target FROM code_security_software_inventory WHERE target LIKE 'resource://%{MARK}' AND NOT EXISTS (SELECT 1 FROM state_kv \
         WHERE key = '{PREFIX}' || replace(substr(target, 12), '{MARK}', ''))"
    );
    if write(db, &format!("DELETE FROM code_security_scan_run WHERE trigger_kind = 'schedule' AND coverage_receipt->>'image_target' IN ({gone});")).await {
        write(db, &format!("DELETE FROM code_security_software_inventory WHERE target IN ({gone});")).await;
    }
    let sql = format!(
        "SELECT r.id, k.value::text, COALESCE(r.p #>> '{{extended,instanceView,osName}}', ''), COALESCE(r.p #>> '{{extended,instanceView,osVersion}}', ''), \
            COALESCE(r.p #>> '{{storageProfile,imageReference,offer}}', '') \
         FROM state_kv k JOIN (SELECT id, properties #> '{{properties,properties}}' AS p FROM ontology_resource WHERE object_type = 'Resource') r \
           ON k.key = '{PREFIX}' || r.id \
         LEFT JOIN code_security_software_inventory i ON i.target = '{RESOURCE}' || r.id || '{MARK}' \
         WHERE i.target IS NULL OR i.tried_at < k.updated_at ORDER BY k.updated_at LIMIT {PER_ROUND}"
    );
    let Ok(rows) = db.query_single_readonly(&sql).await else { return };
    for row in &rows.rows {
        let known: Value = serde_json::from_str(&cell_str(row, 1)).unwrap_or_default();
        let items: Vec<&str> = known["items"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let text = listing(known["system"].as_str().unwrap_or(""), &cell_str(row, 2), &cell_str(row, 3), &cell_str(row, 4), &items, known["cut"] == true);
        let Some(packed) = pack(&text) else { continue };
        if let Err(reason) = keep_software_list(db, repo_root, &format!("{}{MARK}", cell_str(row, 0)), "azure_inventory", Ok(&packed)).await {
            eprintln!("running software: the list of Defender was not compared: {}", reason.replace(['\r', '\n'], " "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_comes_from_the_agent_or_from_the_packages() {
        let items = ["ubuntu|wget_for_linux|1.21.4-1ubuntu4.6", "ubuntu|patch_for_linux|2.7.6-7ubuntu0.24.04.2", "ubuntu|cloud-init_for_linux|26.2-0ubuntu1~24.04.3"];
        let of = |name, version, offer, items: &[&str]| system_of(name, version, offer, items);
        assert_eq!(of("ubuntu", "22.04", "", &items), (String::from("ubuntu"), String::from("22.04")));
        assert_eq!(of("", "", "", &items), (String::from("ubuntu"), String::from("24.04")));
        assert_eq!(of("", "", "RHEL", &[]).0, "rhel");
        assert_eq!(of("Red Hat Enterprise Linux", "9.4", "", &[]), (String::from("rhel"), String::from("9.4")));
        assert_eq!(of("", "", "", &["cisco|os_for_linux|1"]).0, "");
        let text = listing("linux", "", "", "", &["ubuntu|a_for_linux|1\nend"], true);
        assert!(text.starts_with("v\t1\nos\tubuntu\t") && text.ends_with("tvm\tubuntu|a_for_linux|1end\ncut\tnames_from_defender\ncut\tpart_of_the_list\nend\n"));
        assert!(listing("windows", "Windows Server 2022 Datacenter", "10.0", "", &[], false).contains("os\twindows\t\twindows/x64"));
    }
}
