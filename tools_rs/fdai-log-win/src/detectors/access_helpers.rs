//! Pure access-mask, path-classification, and ASCII word-boundary helpers shared by log detectors.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::model::OnPremEvent;

/// Windows File/Directory/Share AccessMask bits that mutate content, delete files, or alter ACLs.
const WRITE_MODIFY_ACCESS_MASK: u32 = 0x500D_0116;

/// Parse a Windows hex (`0x...`) or decimal `AccessMask` string into `u32`.
#[must_use]
pub fn parse_access_mask(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return None;
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex.trim(), 16).ok()
    } else {
        trimmed.parse::<u32>().ok()
    }
}

/// Strictly verify whether a Windows Security `Event 5145`/`4663`/`4656` carries write, append,
/// delete, or ACL-modification rights via `AccessMask` bitmask or `AccessList` tokens.
#[must_use]
pub fn has_write_or_modify_access(ev: &OnPremEvent) -> bool {
    if let Some(mask_raw) = ev.field_ci("AccessMask") {
        if let Some(mask) = parse_access_mask(mask_raw) {
            return (mask & WRITE_MODIFY_ACCESS_MASK) != 0;
        }
    }
    if let Some(access_list) = ev.field_ci("AccessList") {
        let low = access_list.to_ascii_lowercase();
        return low.contains("%%4417")
            || low.contains("%%4418")
            || low.contains("%%4420")
            || low.contains("%%4424")
            || low.contains("%%1537")
            || low.contains("%%1539")
            || low.contains("%%1540")
            || contains_ascii_token(&low, "writedata")
            || contains_ascii_token(&low, "appenddata")
            || contains_ascii_token(&low, "write_dac")
            || contains_ascii_token(&low, "write_owner")
            || contains_ascii_token(&low, "delete")
            || low.contains("write data")
            || low.contains("append data");
    }
    false
}

/// Case-sensitive (caller lowercases) ASCII word-boundary substring check.
#[must_use]
pub fn contains_ascii_token(haystack: &str, token: &str) -> bool {
    if token.is_empty() || haystack.len() < token.len() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let tlen = token.len();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(token) {
        let pos = start + rel;
        let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let right_pos = pos + tlen;
        let right_ok = right_pos >= bytes.len() || !bytes[right_pos].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
        if start >= haystack.len() {
            break;
        }
    }
    false
}

/// Whether a lowercased Windows path lies under a user-writable directory.
#[must_use]
pub(crate) fn user_writable(path: &str) -> bool {
    let dirs = [
        "\\users\\",
        "\\temp\\",
        "\\appdata\\",
        "\\programdata\\",
        "\\perflogs\\",
        "\\$recycle.bin\\",
        "\\downloads\\",
    ];
    dirs.iter().any(|d| path.contains(d))
        && !path.contains("\\programdata\\microsoft\\")
        && !path.contains("\\programdata\\package cache\\")
        && !path.contains("\\users\\default\\")
}

/// Routine IIS setup module registration from system directories.
#[must_use]
pub(crate) fn routine_iis_module_registration(ev: &OnPremEvent) -> bool {
    let cmd = ev.command_line.to_ascii_lowercase();
    if !cmd.contains("appcmd") || !cmd.contains("install module") {
        return false;
    }
    let process = ev
        .process_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let parent = ev
        .parent_process
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let image = cmd
        .split_whitespace()
        .find_map(|arg| arg.strip_prefix("-image:"))
        .unwrap_or("")
        .trim_matches('"');
    (process == "iissetup.exe" || (process == "appcmd.exe" && parent == "iissetup.exe"))
        && (image.starts_with("c:\\windows\\system32\\inetsrv\\")
            || image.starts_with("%windir%\\system32\\inetsrv\\")
            || image.starts_with("%%windir%%\\system32\\inetsrv\\"))
}
