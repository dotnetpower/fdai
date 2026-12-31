// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Gets the list of Windows updates: the one of this program, and the months since then from Microsoft.

use analyzer_sca::osv::open_regular_non_symlink_bounded;
use analyzer_sca::osv::windows_list::WindowsList;
use std::path::Path;
use std::process::{Command, ExitCode};

/// Made with `windows-list` for each version of FDAI.
const OWN: &[u8] = include_bytes!("../data/windows-updates.json");
const SERVICE: &str = "https://api.msrc.microsoft.com/cvrf/v3.0/";
/// The list with the months that were added here. It is not named `.json`, because it is no advisory.
const SAVED: &str = "windows-updates.list";
const MAX_LIST_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MONTHS: usize = 12;
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `2026-Nov`, `2026-11-30` and `Dec-2026` as one number that grows with time.
fn month_number(text: &str) -> Option<u32> {
    let parts: Vec<&str> = text.split('-').collect();
    let year = parts.iter().find_map(|p| p.parse::<u32>().ok().filter(|n| *n > 1990))?;
    let named = |p: &&str| MONTHS.iter().position(|m| m.eq_ignore_ascii_case(p)).map(|m| m as u32);
    let month = parts.iter().find_map(named).or_else(|| parts.get(1)?.parse::<u32>().ok()?.checked_sub(1))?;
    (month < 12).then_some(year * 12 + month)
}

fn get(address: &str) -> Result<Vec<u8>, String> {
    let out = Command::new("curl")
        .args(["-fsS", "--proto", "=https", "--connect-timeout", "10", "--max-time", "120", "--max-filesize", "134217728", "-H", "Accept: application/json", "--"])
        .arg(address)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

/// The addresses of the documents since the list was made. The month before it is read again, because a
/// document grows for some weeks and names the hotpatches, which the records do not.
fn newer_documents(answer: &[u8], as_of: &str) -> Result<Vec<String>, String> {
    let answer: serde_json::Value = serde_json::from_slice(answer).map_err(|e| e.to_string())?;
    let since = month_number(as_of).ok_or("the list of Windows updates has no date")?.saturating_sub(1);
    let mut found: Vec<(u32, String)> = answer["value"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let address = row["CvrfUrl"].as_str()?;
            let id = address.strip_prefix(SERVICE)?.strip_prefix("cvrf/")?;
            let plain = id.len() <= 12 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            let month = month_number(id).filter(|month| plain && *month >= since)?;
            Some((month, address.to_owned()))
        })
        .collect();
    found.sort();
    found.dedup();
    if found.is_empty() {
        return Err(String::from("Microsoft names no monthly document"));
    }
    let more = found.len().saturating_sub(MAX_MONTHS);
    Ok(found.into_iter().skip(more).map(|(_, address)| address).collect())
}

fn add_newer(list: &mut WindowsList) -> Result<(), String> {
    for address in newer_documents(&get(&format!("{SERVICE}updates"))?, list.as_of())? {
        list.add_month(&get(&address)?)?;
    }
    Ok(())
}

/// The list to use, and whether it is as new as was asked for. A download that fails leaves what is known.
pub(crate) fn list(folder: &Path, given: Option<&Path>, renew: bool) -> Result<(WindowsList, bool), String> {
    let read = |path: &Path| open_regular_non_symlink_bounded(path, MAX_LIST_BYTES).ok_or("the list of Windows updates cannot be read");
    if let Some(path) = given {
        return Ok((WindowsList::from_json(&read(path)?)?, true));
    }
    let own = WindowsList::from_json(OWN)?;
    let saved = folder.join(SAVED);
    let mut list = read(&saved).ok().and_then(|text| WindowsList::from_json(&text).ok()).filter(|list| list.as_of() >= own.as_of()).unwrap_or(own);
    if !renew {
        return Ok((list, true));
    }
    let before = list.clone();
    if let Err(reason) = add_newer(&mut list) {
        eprintln!("warning: newer Windows updates were not read: {reason}");
        return Ok((before, false));
    }
    list.made_on(&today());
    let part = saved.with_extension("part");
    if std::fs::write(&part, list.to_json()).and_then(|()| std::fs::rename(&part, &saved)).is_err() {
        let _ = std::fs::remove_file(&part);
    }
    Ok((list, true))
}

/// The day of today as `2026-12-31`, in UTC.
fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let of_year = day - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    format!("{:04}-{month:02}-{:02}", year + era * 400 + i64::from(month <= 2), of_year - (153 * shifted + 2) / 5 + 1)
}

/// `windows-list <archive of all CVE records> <file to write>`
pub(crate) fn run_windows_list(args: &[String]) -> ExitCode {
    let [archive, out] = args else {
        eprintln!("usage: fdai-code-analyzer windows-list <cves.zip> <file>");
        return ExitCode::from(2);
    };
    let made = WindowsList::from_cve_records(Path::new(archive), &today());
    match made.and_then(|list| std::fs::write(out, list.to_json()).map(|()| list).map_err(|e| e.to_string())) {
        Ok(list) => {
            println!("{}", serde_json::json!({ "ok": true, "vulnerabilities": list.len(), "as_of": list.as_of() }));
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("error: {reason}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_of_microsoft_since_the_list_are_read() {
        let answer = serde_json::json!({ "value": [
            { "CvrfUrl": "https://api.msrc.microsoft.com/cvrf/v3.0/cvrf/2026-Sep" },
            { "CvrfUrl": "https://api.msrc.microsoft.com/cvrf/v3.0/cvrf/2026-Oct" },
            { "CvrfUrl": "https://api.msrc.microsoft.com/cvrf/v3.0/cvrf/Dec-2026" },
            { "CvrfUrl": "https://api.msrc.microsoft.com/cvrf/v3.0/cvrf/2026-Dec/../x" },
            { "CvrfUrl": "https://example.com/cvrf/2026-Dec" }] });
        let found = newer_documents(answer.to_string().as_bytes(), "2026-11-20").unwrap();
        let ids: Vec<_> = found.iter().filter_map(|a| a.rsplit('/').next()).collect();
        assert_eq!(ids, ["2026-Oct", "Dec-2026"]);
        assert!(newer_documents(b"{}", "2026-11-20").is_err());
        assert_eq!(month_number("2026-01-31"), month_number("2026-Jan"));
    }

    #[test]
    fn the_list_of_this_program_is_complete() {
        let own = WindowsList::from_json(OWN).unwrap();
        assert!(own.len() > 5_000 && month_number(own.as_of()).is_some());
        let folder = std::env::temp_dir().join("fdai-no-such-folder");
        assert!(list(&folder, None, false).is_ok_and(|(list, complete)| complete && list == own));
        assert!(today().len() == 10 && today().as_str() > "2026-12-01");
    }
}
