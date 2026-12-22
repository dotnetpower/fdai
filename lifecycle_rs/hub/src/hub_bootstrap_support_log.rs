//! Minimal, deterministic-pseudonymized install support log builder for Lifecycle Hub bootstrap.
//!
//! Produces a compact, memory-only diagnostic snapshot safe for customer environments with
//! restricted operator access: secrets are redacted outright while customer identifiers
//! (subscriptions, tenants, emails, resource groups, IPs, custom hosts) are deterministically
//! pseudonymized per session so troubleshooting can still correlate mismatches without leaking PII.

use super::*;
use crate::hub_bootstrap_exec::redact_log_secrets;
use std::collections::{BTreeMap, HashSet};

const MAX_SUPPORT_LOG_BYTES: usize = 16 * 1024;
const MAX_EVENT_ENTRIES: usize = 60;
const MAX_EXEC_EXCERPT_LINES: usize = 55;
const MAX_EXEC_EXCERPT_BYTES: usize = 7 * 1024;

const ALLOWLISTED_PUBLIC_HOSTS: &[&str] = &[
    "management.azure.com",
    "login.microsoftonline.com",
    "graph.microsoft.com",
    "mcr.microsoft.com",
    "portal.azure.com",
    "hub.msfdai.com",
    "github.com",
    "api.github.com",
    "raw.githubusercontent.com",
    "registry.npmjs.org",
    "localhost",
    "127.0.0.1",
];

const AZURE_RESOURCE_SUFFIXES: &[&str] = &[
    ".privatelink.postgres.database.azure.com",
    ".postgres.database.azure.com",
    ".privatelink.vaultcore.azure.net",
    ".vault.azure.net",
    ".privatelink.azurecr.io",
    ".azurecr.io",
    ".privatelink.blob.core.windows.net",
    ".blob.core.windows.net",
    ".privatelink.azurecontainerapps.io",
    ".azurecontainerapps.io",
    ".azurewebsites.net",
    ".azmk8s.io",
    ".database.windows.net",
];

const GENERIC_NON_IDENTIFIER_WORDS: &[&str] = &[
    "console",
    "lifecycle-hub",
    "container-apps",
    "aks",
    "postgres-aca",
    "postgres-flex",
    "production",
    "test",
    "public",
    "private",
    "restricted",
    "auto",
    "custom",
    "default",
    "stable",
    "latest",
    "lite-observe-alert",
    "standard-sre",
    "full-enterprise",
    "enabled",
    "disabled",
    "none",
    "null",
    "true",
    "false",
];

#[derive(Clone, Debug, Default)]
pub(crate) struct MaskingStats {
    pub secrets: usize,
    pub uuids: usize,
    pub emails: usize,
    pub ips: usize,
    pub hosts: usize,
    pub identifiers: usize,
}

impl MaskingStats {
    pub(crate) fn total(&self) -> usize {
        self.secrets + self.uuids + self.emails + self.ips + self.hosts + self.identifiers
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({
            "secrets": self.secrets,
            "uuids": self.uuids,
            "emails": self.emails,
            "ips": self.ips,
            "hosts": self.hosts,
            "identifiers": self.identifiers,
            "total": self.total(),
        })
    }
}

#[derive(Clone, Debug)]
struct RegisteredIdentifier {
    raw_lower: String,
    replacement: String,
    category: &'static str,
}

pub(crate) struct SupportLogMasker {
    salt: String,
    registered: Vec<RegisteredIdentifier>,
    pub(crate) stats: MaskingStats,
}

impl SupportLogMasker {
    pub(crate) fn new(session_salt: &str) -> Self {
        Self {
            salt: session_salt.to_string(),
            registered: Vec::new(),
            stats: MaskingStats::default(),
        }
    }

    fn short_hash(&self, kind: &str, value: &str) -> String {
        // Keyed 64-bit FNV-1a over (session_salt, kind, normalized value) -> 4 hex chars.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for part in [self.salt.as_bytes(), b":", kind.as_bytes(), b":", value.as_bytes()] {
            for &b in part {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        format!("{:04x}", (h ^ (h >> 32)) as u16)
    }

    pub(crate) fn pseudonym(&self, prefix: &str, raw: &str) -> String {
        let norm = raw.trim().to_ascii_lowercase();
        format!("{prefix}#{}", self.short_hash(prefix, &norm))
    }

    fn pseudonym_email(&self, raw: &str) -> String {
        let norm = raw.trim().to_ascii_lowercase();
        if let Some((local, domain)) = norm.split_once('@') {
            format!(
                "user#{}@domain#{}",
                self.short_hash("user", local),
                self.short_hash("domain", domain)
            )
        } else {
            self.pseudonym("user", &norm)
        }
    }

    fn pseudonym_host(&self, host: &str) -> Option<String> {
        let norm = host.trim().to_ascii_lowercase();
        if norm.is_empty()
            || norm.starts_with("host#")
            || norm.starts_with("priv")
            || norm.starts_with("pub-ip#")
            || ALLOWLISTED_PUBLIC_HOSTS.contains(&norm.as_str())
        {
            return None;
        }
        for suffix in AZURE_RESOURCE_SUFFIXES {
            if norm.ends_with(suffix) && norm.len() > suffix.len() {
                return Some(format!("host#{}{suffix}", self.short_hash("host", &norm)));
            }
        }
        Some(format!("host#{}", self.short_hash("host", &norm)))
    }

    pub(crate) fn register_identifier(&mut self, prefix: &str, raw: &str, category: &'static str) {
        let trimmed = raw.trim();
        if trimmed.len() < 3 {
            return;
        }
        let lower = trimmed.to_ascii_lowercase();
        if GENERIC_NON_IDENTIFIER_WORDS.contains(&lower.as_str())
            || ALLOWLISTED_PUBLIC_HOSTS.contains(&lower.as_str())
        {
            return;
        }
        if self.registered.iter().any(|r| r.raw_lower == lower) {
            return;
        }
        let replacement = if category == "emails" {
            self.pseudonym_email(trimmed)
        } else if category == "hosts" {
            match self.pseudonym_host(trimmed) {
                Some(h) => h,
                None => return,
            }
        } else {
            self.pseudonym(prefix, trimmed)
        };
        self.registered.push(RegisteredIdentifier {
            raw_lower: lower,
            replacement,
            category,
        });
        // Longest first so composite identifiers match before substrings.
        self.registered
            .sort_by(|a, b| b.raw_lower.len().cmp(&a.raw_lower.len()));
    }

    pub(crate) fn register_url_host(&mut self, url: &str) {
        let trimmed = url.trim();
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or("");
        let authority = rest.split('/').next().unwrap_or("");
        let host = authority
            .rsplit('@')
            .next()
            .unwrap_or(authority)
            .split(':')
            .next()
            .unwrap_or("");
        if !host.is_empty() {
            self.register_identifier("host", host, "hosts");
        }
    }

    fn bump(&mut self, category: &str) {
        match category {
            "secrets" => self.stats.secrets += 1,
            "uuids" => self.stats.uuids += 1,
            "emails" => self.stats.emails += 1,
            "ips" => self.stats.ips += 1,
            "hosts" => self.stats.hosts += 1,
            _ => self.stats.identifiers += 1,
        }
    }

    pub(crate) fn mask_line(&mut self, raw: &str) -> String {
        let mut s = strip_ansi_and_cr(raw);
        let lower = s.to_ascii_lowercase();
        if lower.contains("begin private key")
            || lower.contains("begin rsa private key")
            || lower.contains("begin ec private key")
            || lower.contains("begin openssh private key")
        {
            self.stats.secrets += 1;
            return String::from("[REDACTED_PRIVATE_KEY]");
        }

        // 1. Secrets (tokens, credentials, query signatures, embedded URL creds, JWTs).
        s = self.mask_secrets(&s);

        // 2. Registered session identifiers (exact case-insensitive replacement, longest first).
        let registered = self.registered.clone();
        for item in &registered {
            let (next, hits) = replace_case_insensitive_bounded(&s, &item.raw_lower, &item.replacement);
            if hits > 0 {
                s = next;
                for _ in 0..hits {
                    self.bump(item.category);
                }
            }
        }

        // 3. Workstation home directories (/home/<user>/, /Users/<user>/, C:\Users\<user>\).
        s = self.mask_home_paths(&s);

        // 4. Generic email/UPN addresses.
        s = self.mask_emails(&s);

        // 5. Generic UUIDs (8-4-4-4-12 hex).
        s = self.mask_uuids(&s);

        // 6. Customer FQDNs / URL hosts (preserving Azure service suffixes & public platform hosts).
        s = self.mask_hosts_and_urls(&s);

        // 7. IPv4 addresses and CIDRs (preserving RFC1918 class + /prefix length).
        s = self.mask_ipv4_and_cidrs(&s);

        s
    }

    fn mask_secrets(&mut self, input: &str) -> String {
        let mut s = redact_log_secrets(input);
        let redacted_diff = s.matches("[REDACTED]").count().saturating_sub(input.matches("[REDACTED]").count());
        self.stats.secrets += redacted_diff;

        // Also redact postgres://user:pass@host or https://user:pass@host credentials.
        for scheme in ["postgresql://", "postgres://", "https://", "http://"] {
            let mut cursor = 0usize;
            while let Some(rel) = s[cursor..].to_ascii_lowercase().find(scheme) {
                let start = cursor + rel + scheme.len();
                let tail = &s[start..];
                let end_url = tail
                    .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ',' | ';'))
                    .unwrap_or(tail.len());
                let authority = tail[..end_url].split('/').next().unwrap_or("");
                if let Some(at_idx) = authority.rfind('@') {
                    let creds = &authority[..at_idx];
                    if creds.contains(':') && !creds.contains("[REDACTED]") {
                        let repl = format!("{}[REDACTED]@{}", &s[..start], &s[start + at_idx + 1..]);
                        s = repl;
                        self.stats.secrets += 1;
                        cursor = start + "[REDACTED]@".len();
                        continue;
                    }
                }
                cursor = start + end_url;
            }
        }

        // Redact raw JWTs (eyJ... . eyJ... . sig).
        let mut out = String::with_capacity(s.len());
        let bytes = s.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i..].starts_with(b"eyJ") {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b'.'))
                {
                    i += 1;
                }
                let candidate = &s[start..i];
                let parts: Vec<&str> = candidate.split('.').collect();
                if parts.len() == 3 && parts[0].len() >= 10 && parts[1].len() >= 10 && parts[2].len() >= 8 {
                    out.push_str("[REDACTED_JWT]");
                    self.stats.secrets += 1;
                } else {
                    out.push_str(candidate);
                }
            } else {
                let ch = s[i..].chars().next().unwrap_or(' ');
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        out
    }

    fn mask_home_paths(&mut self, input: &str) -> String {
        let mut s = input.to_string();
        for prefix in ["/home/", "/Users/", "C:\\Users\\", "c:\\users\\"] {
            let mut cursor = 0usize;
            while let Some(rel) = s[cursor..].find(prefix) {
                let user_start = cursor + rel + prefix.len();
                let sep = if prefix.contains('\\') { '\\' } else { '/' };
                let rest = &s[user_start..];
                let user_len = rest
                    .find(|c: char| c == sep || c.is_whitespace() || matches!(c, '"' | '\'' | ':' | ',' | ')'))
                    .unwrap_or(rest.len());
                let user = &rest[..user_len];
                if !user.is_empty() && user != "[USER]" {
                    s = format!("{}[USER]{}", &s[..user_start], &rest[user_len..]);
                    self.stats.identifiers += 1;
                    cursor = user_start + "[USER]".len();
                } else {
                    cursor = user_start + user_len;
                }
            }
        }
        s
    }

    fn mask_emails(&mut self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let bytes = input.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'@' {
                // Find local part backwards in `out`.
                let local_start = out
                    .rfind(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-' | '#')))
                    .map(|idx| idx + 1)
                    .unwrap_or(0);
                let local = out[local_start..].to_string();
                let mut dom_end = i + 1;
                while dom_end < bytes.len()
                    && (bytes[dom_end].is_ascii_alphanumeric() || matches!(bytes[dom_end], b'.' | b'-' | b'#'))
                {
                    dom_end += 1;
                }
                let domain = &input[i + 1..dom_end];
                let already_masked = local.starts_with("user#") && domain.starts_with("domain#");
                let looks_like_email = !local.is_empty()
                    && !local.contains('#')
                    && domain.contains('.')
                    && domain.len() >= 4
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
                    && domain
                        .rsplit('.')
                        .next()
                        .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()));
                if !already_masked && looks_like_email {
                    out.truncate(local_start);
                    let raw_email = format!("{local}@{domain}");
                    out.push_str(&self.pseudonym_email(&raw_email));
                    self.stats.emails += 1;
                    i = dom_end;
                    continue;
                }
            }
            let ch = input[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn mask_uuids(&mut self, input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0usize;
        while i < bytes.len() {
            if i + 36 <= bytes.len() && is_uuid_at(bytes, i) {
                let prev_ok = i == 0 || !bytes[i - 1].is_ascii_hexdigit();
                let next_ok = i + 36 == bytes.len() || !bytes[i + 36].is_ascii_hexdigit();
                if prev_ok && next_ok {
                    let raw_uuid = &input[i..i + 36];
                    out.push_str(&self.pseudonym("id", raw_uuid));
                    self.stats.uuids += 1;
                    i += 36;
                    continue;
                }
            }
            let ch = input[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    fn mask_hosts_and_urls(&mut self, input: &str) -> String {
        let mut s = input.to_string();
        // 1. Mask URL hosts after http:// or https://
        for scheme in ["https://", "http://"] {
            let mut cursor = 0usize;
            while let Some(rel) = s[cursor..].to_ascii_lowercase().find(scheme) {
                let host_start = cursor + rel + scheme.len();
                let rest = &s[host_start..];
                let host_end = rest
                    .find(|c: char| {
                        c.is_whitespace() || matches!(c, '/' | ':' | '?' | '#' | '"' | '\'' | ')' | ',' | ';' | ']')
                    })
                    .unwrap_or(rest.len());
                let host = &rest[..host_end];
                if !host.is_empty() && !is_ipv4_literal(host) {
                    if let Some(masked) = self.pseudonym_host(host) {
                        s = format!("{}{}{}", &s[..host_start], masked, &rest[host_end..]);
                        self.stats.hosts += 1;
                        cursor = host_start + masked.len();
                        continue;
                    }
                }
                cursor = host_start + host_end;
            }
        }

        // 2. Mask bare customer Azure FQDNs (without scheme) while keeping the Azure service suffix.
        for suffix in AZURE_RESOURCE_SUFFIXES {
            let mut cursor = 0usize;
            while let Some(rel) = s[cursor..].to_ascii_lowercase().find(suffix) {
                let suf_start = cursor + rel;
                let suf_end = suf_start + suffix.len();
                let mut host_start = suf_start;
                while host_start > 0 {
                    let b = s.as_bytes()[host_start - 1];
                    if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'#') {
                        host_start -= 1;
                    } else {
                        break;
                    }
                }
                let full_host = &s[host_start..suf_end];
                if full_host.len() > suffix.len() && !full_host.starts_with("host#") {
                    if let Some(masked) = self.pseudonym_host(full_host) {
                        s = format!("{}{}{}", &s[..host_start], masked, &s[suf_end..]);
                        self.stats.hosts += 1;
                        cursor = host_start + masked.len();
                        continue;
                    }
                }
                cursor = suf_end;
            }
        }
        s
    }

    fn mask_ipv4_and_cidrs(&mut self, input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i].is_ascii_digit() {
                let prev_ok = i == 0
                    || !(bytes[i - 1].is_ascii_alphanumeric()
                        || matches!(bytes[i - 1], b'.' | b'_' | b'-' | b'#'));
                if prev_ok {
                    if let Some((end_idx, octets, cidr_suffix)) = parse_ipv4_token(input, i) {
                        let next_ok = end_idx == bytes.len()
                            || !(bytes[end_idx].is_ascii_alphanumeric()
                                || matches!(bytes[end_idx], b'.' | b'_'));
                        if next_ok {
                            let ip_only = format!("{}.{}.{}.{}", octets[0], octets[1], octets[2], octets[3]);
                            if ip_only == "127.0.0.1" || ip_only == "0.0.0.0" {
                                out.push_str(&input[i..end_idx]);
                            } else {
                                let prefix = if octets[0] == 10 {
                                    "priv10"
                                } else if octets[0] == 172 && (16..=31).contains(&octets[1]) {
                                    "priv172"
                                } else if octets[0] == 192 && octets[1] == 168 {
                                    "priv192"
                                } else {
                                    "pub-ip"
                                };
                                out.push_str(&self.pseudonym(prefix, &ip_only));
                                if let Some(cidr) = cidr_suffix {
                                    out.push_str(cidr);
                                }
                                self.stats.ips += 1;
                            }
                            i = end_idx;
                            continue;
                        }
                    }
                }
            }
            let ch = input[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }
}

fn strip_ansi_and_cr(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            i += 2;
            while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'\r' {
            i += 1;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_uuid_at(bytes: &[u8], start: usize) -> bool {
    if start + 36 > bytes.len() {
        return false;
    }
    for (offset, &b) in bytes[start..start + 36].iter().enumerate() {
        if matches!(offset, 8 | 13 | 18 | 23) {
            if b != b'-' {
                return false;
            }
        } else if !b.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn is_ipv4_literal(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| p.parse::<u8>().is_ok())
}

fn parse_ipv4_token(input: &str, start: usize) -> Option<(usize, [u8; 4], Option<&str>)> {
    let rest = &input[start..];
    let mut pos = 0usize;
    let mut octets = [0u8; 4];
    for (idx, slot) in octets.iter_mut().enumerate() {
        let seg_start = pos;
        while pos < rest.len() && rest.as_bytes()[pos].is_ascii_digit() && pos - seg_start < 3 {
            pos += 1;
        }
        if pos == seg_start {
            return None;
        }
        let val: u8 = rest[seg_start..pos].parse().ok()?;
        *slot = val;
        if idx < 3 {
            if pos >= rest.len() || rest.as_bytes()[pos] != b'.' {
                return None;
            }
            pos += 1;
        }
    }
    // Reject version strings like 1.2.3.4.5
    if pos < rest.len() && rest.as_bytes()[pos] == b'.' {
        return None;
    }
    let mut cidr_suffix = None;
    if pos < rest.len() && rest.as_bytes()[pos] == b'/' {
        let slash = pos;
        pos += 1;
        let p_start = pos;
        while pos < rest.len() && rest.as_bytes()[pos].is_ascii_digit() && pos - p_start < 2 {
            pos += 1;
        }
        if let Ok(mask_len) = rest[p_start..pos].parse::<u8>() {
            if mask_len <= 32 {
                cidr_suffix = Some(&rest[slash..pos]);
            } else {
                pos = slash;
            }
        } else {
            pos = slash;
        }
    }
    Some((start + pos, octets, cidr_suffix))
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn replace_case_insensitive_bounded(input: &str, needle_lower: &str, replacement: &str) -> (String, usize) {
    if needle_lower.is_empty() || input.len() < needle_lower.len() {
        return (input.to_string(), 0);
    }
    let input_lower = input.to_ascii_lowercase();
    if input_lower.len() != input.len() {
        // Non-ASCII case folding length mismatch fallback: do exact match only.
        let count = input.matches(needle_lower).count();
        return (input.replace(needle_lower, replacement), count);
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    let mut hits = 0usize;
    while let Some(rel) = input_lower[cursor..].find(needle_lower) {
        let start = cursor + rel;
        let end = start + needle_lower.len();
        let left_ok = start == 0 || !is_ident_char(bytes[start - 1]);
        let right_ok = end == bytes.len() || !is_ident_char(bytes[end]);
        if left_ok && right_ok {
            out.push_str(&input[cursor..start]);
            out.push_str(replacement);
            hits += 1;
            cursor = end;
        } else {
            out.push_str(&input[cursor..start + 1]);
            cursor = start + 1;
        }
    }
    if hits == 0 {
        return (input.to_string(), 0);
    }
    out.push_str(&input[cursor..]);
    (out, hits)
}

fn is_high_signal_exec_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("error")
        || lower.contains("fail")
        || lower.contains("warn")
        || lower.contains("denied")
        || lower.contains("forbidden")
        || lower.contains("unauthorized")
        || lower.contains("quota")
        || lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("handoff")
        || lower.contains("ready")
        || lower.contains("exit")
        || lower.contains("exception")
        || lower.contains("http ")
        || lower.contains("===")
        || lower.starts_with('[')
}

pub(crate) fn extract_compact_exec_excerpt(
    raw_log: &str,
    max_lines: usize,
    max_bytes: usize,
) -> (Vec<String>, usize, bool) {
    let cleaned = strip_ansi_and_cr(raw_log);
    let mut collapsed: Vec<String> = Vec::new();
    let mut prev_norm: Option<String> = None;
    let mut repeat_count: usize = 0;

    for raw_line in cleaned.lines() {
        let line = raw_line.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        let norm = line.trim().to_string();
        if prev_norm.as_deref() == Some(norm.as_str()) {
            repeat_count += 1;
            continue;
        }
        if repeat_count > 0 {
            collapsed.push(format!("... (repeated {repeat_count}x)"));
            repeat_count = 0;
        }
        collapsed.push(line.to_string());
        prev_norm = Some(norm);
    }
    if repeat_count > 0 {
        collapsed.push(format!("... (repeated {repeat_count}x)"));
    }

    let total_lines = collapsed.len();
    if total_lines == 0 {
        return (Vec::new(), 0, false);
    }

    let mut selected_indices: Vec<usize> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    let tail_keep = max_lines.min(35);
    let tail_start = total_lines.saturating_sub(tail_keep);

    if total_lines <= max_lines {
        selected_indices.extend(0..total_lines);
    } else {
        // Keep high-signal lines from earlier output, then the most recent tail.
        let signal_budget = max_lines.saturating_sub(tail_keep);
        for (idx, line) in collapsed.iter().enumerate().take(tail_start) {
            if selected_indices.len() >= signal_budget {
                break;
            }
            if is_high_signal_exec_line(line) && seen.insert(idx) {
                selected_indices.push(idx);
            }
        }
        for idx in tail_start..total_lines {
            if seen.insert(idx) {
                selected_indices.push(idx);
            }
        }
        selected_indices.sort_unstable();
    }

    let mut result: Vec<String> = Vec::new();
    let mut omitted_earlier = false;
    let mut prev_idx: Option<usize> = None;
    let mut bytes_used = 0usize;
    let mut truncated = total_lines > selected_indices.len();

    for idx in selected_indices {
        if let Some(prev) = prev_idx {
            if idx > prev + 1 {
                let skipped = idx - prev - 1;
                let marker = format!("... ({skipped} lines omitted)");
                if bytes_used + marker.len() + 1 <= max_bytes {
                    bytes_used += marker.len() + 1;
                    result.push(marker);
                }
                omitted_earlier = true;
            }
        } else if idx > 0 {
            let marker = format!("... ({idx} earlier lines omitted)");
            if bytes_used + marker.len() + 1 <= max_bytes {
                bytes_used += marker.len() + 1;
                result.push(marker);
            }
            omitted_earlier = true;
        }
        let mut line = collapsed[idx].clone();
        if line.len() > 400 {
            let mut cut = 400;
            while cut > 0 && !line.is_char_boundary(cut) {
                cut -= 1;
            }
            line.truncate(cut);
            line.push_str("...[truncated]");
        }
        if bytes_used + line.len() + 1 > max_bytes {
            truncated = true;
            break;
        }
        bytes_used += line.len() + 1;
        result.push(line);
        prev_idx = Some(idx);
    }
    if omitted_earlier {
        truncated = true;
    }
    (result, total_lines, truncated)
}

pub(super) fn build_bootstrap_support_log(
    guard: &BootstrapSessionState,
    hub: &LifecycleHubState,
    level_filter: &str,
) -> Value {
    let generated_at = format_unix_rfc3339(now_unix_secs());
    let mut masker = SupportLogMasker::new(&guard.csrf_token);

    // Register known customer/session identifiers before masking anything so they map
    // consistently to semantic pseudonyms (sub#, tenant#, rg#, vnet#, user#@domain#, host#).
    let (sub_id, sub_name) = guard.active_subscription();
    let tenant_id = guard
        .accounts
        .first()
        .and_then(|a| a.get("tenant_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let account_user = guard
        .accounts
        .first()
        .and_then(|a| a.get("user"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let entra_session = hub.entra_session.read().ok().and_then(|g| g.clone());

    if let Some(ref s) = sub_id {
        masker.register_identifier("sub", s, "uuids");
    }
    if let Some(ref s) = sub_name {
        masker.register_identifier("sub-name", s, "identifiers");
    }
    if let Some(ref t) = tenant_id {
        masker.register_identifier("tenant", t, "uuids");
    }
    if let Some(ref e) = entra_session {
        masker.register_identifier("tenant", &e.tenant_id, "uuids");
        masker.register_identifier("user", &e.principal, "emails");
    }
    if let Some(ref u) = account_user {
        masker.register_identifier("user", u, "emails");
    }
    if let Some(ref app_id) = guard.console_entra_app_id {
        masker.register_identifier("app", app_id, "uuids");
    }
    if let Some(ref tid) = guard.hub_entra_tenant_id {
        masker.register_identifier("tenant", tid, "uuids");
    }
    if let Some(ref cid) = guard.hub_entra_client_id {
        masker.register_identifier("app", cid, "uuids");
    }
    let (eff_rg, rg_mode, _) =
        guard.effective_resource_group_for(&guard.runtime_platform, &guard.region, sub_id.as_deref());
    masker.register_identifier("rg", &eff_rg, "identifiers");
    if let Some(ref rg) = guard.resource_group {
        masker.register_identifier("rg", rg, "identifiers");
    }
    if let Some(ref dns_rg) = guard.private_dns_resource_group {
        masker.register_identifier("rg", dns_rg, "identifiers");
    }
    if let Some(ref vnet) = guard.vnet_name {
        masker.register_identifier("vnet", vnet, "identifiers");
    }
    if let Some(ref hub_app) = guard.hub_app_name {
        masker.register_identifier("app-name", hub_app, "identifiers");
    }
    if !guard.naming.prefix.trim().is_empty() {
        masker.register_identifier("prefix", &guard.naming.prefix, "identifiers");
    }
    if let Some(ref url) = guard.console_url {
        masker.register_url_host(url);
    }
    if let Some(ref exec) = guard.execution {
        if let Some(ref rg) = exec.resource_group {
            masker.register_identifier("rg", rg, "identifiers");
        }
        if let Some(ref url) = exec.console_url {
            masker.register_url_host(url);
        }
    }

    // Masked scope summary.
    let masked_sub = sub_id
        .as_deref()
        .map(|s| masker.mask_line(s))
        .unwrap_or_else(|| String::from("none"));
    let masked_tenant = tenant_id
        .as_deref()
        .or_else(|| entra_session.as_ref().map(|e| e.tenant_id.as_str()))
        .map(|t| masker.mask_line(t))
        .unwrap_or_else(|| String::from("none"));
    let masked_rg = masker.mask_line(&eff_rg);
    let masked_vnet = guard
        .vnet_name
        .as_deref()
        .map(|v| masker.mask_line(v))
        .unwrap_or_else(|| String::from("auto"));
    let masked_vnet_cidr = guard
        .vnet_cidr
        .as_deref()
        .map(|c| masker.mask_line(c))
        .unwrap_or_else(|| String::from("default"));
    let masked_message = masker.mask_line(&guard.message);

    // Toolchain snapshot (non-sensitive local tool presence only).
    let toolchain = probe_local_toolchain();
    let toolchain_summary: BTreeMap<String, String> = toolchain
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(k, v)| {
                    let present = v.as_bool().unwrap_or(false);
                    (
                        k.clone(),
                        String::from(if present { "ok" } else { "missing" }),
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    // Permissions summary.
    let perm_line = if let Some(ref p) = guard.permissions_probe {
        format!(
            "probed=true sub_role={} rbac={} entra={} policy_providers={} ({}/{}) split_priv={}",
            p.subscription_role,
            p.rbac_delegation,
            p.entra_directory,
            p.policy_and_providers,
            p.registered_providers,
            p.total_providers,
            p.split_privilege_mode
        )
    } else {
        format!("probed=false accounts={}", guard.accounts.len())
    };

    // Event log ring filtered & masked.
    let has_errors = guard.logs.iter().any(|e| e.level == "error")
        || matches!(guard.phase.as_str(), "failed" | "blocked")
        || guard.error_code.is_some();
    let has_warnings = guard.logs.iter().any(|e| e.level == "warn")
        || matches!(guard.phase.as_str(), "interrupted" | "unverified");

    let filtered_events: Vec<&BootstrapLogEntry> = guard
        .logs
        .iter()
        .filter(|e| level_filter == "all" || e.level == level_filter)
        .collect();
    let events_truncated = filtered_events.len() > MAX_EVENT_ENTRIES;
    let slice_start = filtered_events.len().saturating_sub(MAX_EVENT_ENTRIES);
    let mut masked_events: Vec<Value> = Vec::new();
    let mut event_lines: Vec<String> = Vec::new();
    for entry in &filtered_events[slice_start..] {
        let masked_msg = masker.mask_line(&entry.message);
        let short_ts = entry
            .timestamp
            .split('T')
            .nth(1)
            .map(|s| s.trim_end_matches('Z'))
            .unwrap_or(&entry.timestamp);
        event_lines.push(format!(
            "[{short_ts}] [{}] [{}] {}",
            entry.level.to_ascii_uppercase(),
            entry.stage,
            masked_msg
        ));
        masked_events.push(json!({
            "seq": entry.seq,
            "timestamp": entry.timestamp,
            "level": entry.level,
            "stage": entry.stage,
            "message": masked_msg,
        }));
    }

    // Execution record + compact masked output excerpt.
    let mut exec_summary_json = Value::Null;
    let mut exec_lines_out: Vec<String> = Vec::new();
    let mut exec_excerpt_truncated = false;
    let mut exec_total_raw_lines = 0usize;

    if let Some(ref exec) = guard.execution {
        let (raw_excerpt, total_raw, was_trunc) =
            extract_compact_exec_excerpt(&exec.log_tail, MAX_EXEC_EXCERPT_LINES, MAX_EXEC_EXCERPT_BYTES);
        exec_total_raw_lines = total_raw;
        exec_excerpt_truncated = was_trunc;
        for line in raw_excerpt {
            exec_lines_out.push(masker.mask_line(&line));
        }
        exec_summary_json = json!({
            "job_id": exec.job_id,
            "status": exec.status,
            "dry_run": exec.dry_run,
            "exit_code": exec.exit_code,
            "error_code": exec.error_code,
            "started_at": exec.started_at,
            "finished_at": exec.finished_at,
            "current_stage": exec.current_stage,
            "failed_stage": exec.failed_stage,
            "resume_from_stage": exec.resume_from_stage,
            "completed_stages": exec.completed_stages,
            "skipped_stages": exec.skipped_stages,
            "console_url": exec.console_url.as_deref().map(|u| masker.mask_line(u)),
            "excerpt_lines": exec_lines_out.len(),
            "raw_lines": exec_total_raw_lines,
            "truncated": exec_excerpt_truncated,
        });
    }

    // Failure diagnosis (masked).
    let failure_diag_json = guard.last_failure_diagnosis.as_ref().map(|d| {
        let cat = d.get("category").and_then(Value::as_str).unwrap_or("unknown");
        let retryable = d.get("retryable").and_then(Value::as_bool).unwrap_or(false);
        let is_handoff = d.get("is_handoff").and_then(Value::as_bool).unwrap_or(false);
        let remediation = d
            .get("remediation")
            .and_then(Value::as_str)
            .map(|r| masker.mask_line(r))
            .unwrap_or_default();
        let error_detail = d
            .get("error_detail")
            .and_then(Value::as_str)
            .map(|e| {
                e.lines()
                    .map(|l| masker.mask_line(l))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|e| !e.is_empty());
        let mut obj = json!({
            "category": cat,
            "retryable": retryable,
            "is_handoff": is_handoff,
            "remediation": remediation,
        });
        if let Some(detail) = error_detail {
            obj["error_detail"] = Value::String(detail);
        }
        obj
    });

    // Assemble compact AI-ready text report.
    let mut text = String::new();
    text.push_str("=== FDAI Lifecycle Hub Install Support Log (Masked) ===\n");
    text.push_str(&format!("generated_at: {generated_at}\n"));
    text.push_str(&format!(
        "phase: {} | action: {} | error_code: {} | ready: {}\n",
        guard.phase,
        guard.action.as_deref().unwrap_or("none"),
        guard.error_code.as_deref().unwrap_or("none"),
        guard.deployment_ready
    ));
    text.push_str(&format!("status_message: {masked_message}\n"));
    text.push_str(&format!(
        "target: {} | edition: {} | release: {} (channel: {})\n",
        guard.install_target,
        guard.edition,
        guard.release_version.as_deref().unwrap_or("auto"),
        guard.release_channel.as_deref().unwrap_or("default")
    ));
    text.push_str(&format!(
        "matrix: {} + {} | mode: {} | region: {}\n",
        guard.runtime_platform, guard.database_placement, guard.deployment_mode, guard.region
    ));
    text.push_str(&format!(
        "network: {} (dns: {}) | vnet: {} | cidr: {}\n",
        guard.network_access_mode, guard.private_dns_mode, masked_vnet, masked_vnet_cidr
    ));
    text.push_str(&format!(
        "scope: sub={masked_sub} | tenant={masked_tenant} | rg={masked_rg} ({rg_mode})\n"
    ));
    text.push_str(&format!("permissions: {perm_line}\n"));
    let tc_str = toolchain_summary
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(" ");
    text.push_str(&format!("toolchain: {tc_str}\n"));

    if let Some(ref exec) = guard.execution {
        text.push_str("\n--- Execution Summary ---\n");
        text.push_str(&format!(
            "job_id: {} | dry_run: {} | status: {} | exit_code: {}\n",
            exec.job_id,
            exec.dry_run,
            exec.status,
            exec.exit_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| String::from("running"))
        ));
        text.push_str(&format!(
            "started_at: {} | finished_at: {}\n",
            exec.started_at,
            exec.finished_at.as_deref().unwrap_or("in_progress")
        ));
        if exec.failed_stage.is_some() || exec.resume_from_stage.is_some() || !exec.completed_stages.is_empty() {
            text.push_str(&format!(
                "stages: completed=[{}] | failed={} | resume_from={}\n",
                exec.completed_stages.join(","),
                exec.failed_stage.as_deref().unwrap_or("none"),
                exec.resume_from_stage.as_deref().unwrap_or("none"),
            ));
        }
        if let Some(ref code) = exec.error_code {
            text.push_str(&format!("exec_error_code: {code}\n"));
        }
    }

    if let Some(ref diag) = failure_diag_json {
        text.push_str(&format!(
            "diagnosis: category={} retryable={} handoff={}\n",
            diag.get("category").and_then(Value::as_str).unwrap_or("unknown"),
            diag.get("retryable").and_then(Value::as_bool).unwrap_or(false),
            diag.get("is_handoff").and_then(Value::as_bool).unwrap_or(false),
        ));
        if let Some(rem) = diag.get("remediation").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            text.push_str(&format!("remediation: {rem}\n"));
        }
        if let Some(detail) = diag.get("error_detail").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            text.push_str(&format!("error_detail: {detail}\n"));
        }
    }

    text.push_str(&format!(
        "\n--- Events ({}{}) ---\n",
        event_lines.len(),
        if events_truncated { ", latest shown" } else { "" }
    ));
    if event_lines.is_empty() {
        text.push_str("(no diagnostic events recorded yet)\n");
    } else {
        for line in &event_lines {
            text.push_str(line);
            text.push('\n');
        }
    }

    if !exec_lines_out.is_empty() {
        text.push_str(&format!(
            "\n--- Execution Output Excerpt ({}/{} lines, masked) ---\n",
            exec_lines_out.len(),
            exec_total_raw_lines
        ));
        for line in &exec_lines_out {
            text.push_str(line);
            text.push('\n');
        }
    }

    let mut text_truncated = events_truncated || exec_excerpt_truncated;
    if text.len() > MAX_SUPPORT_LOG_BYTES {
        let mut cut = MAX_SUPPORT_LOG_BYTES.saturating_sub(48);
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("\n... [support log truncated at 16 KiB limit]\n");
        text_truncated = true;
    }

    let stats_json = masker.stats.to_json();
    let structured = json!({
        "generated_at": generated_at,
        "masked": true,
        "masking_mode": "deterministic_session_pseudonym",
        "phase": guard.phase,
        "action": guard.action,
        "error_code": guard.error_code,
        "deployment_ready": guard.deployment_ready,
        "status_message": masked_message,
        "profile": {
            "install_target": guard.install_target,
            "edition": guard.edition,
            "release_version": guard.release_version,
            "release_channel": guard.release_channel,
            "runtime_platform": guard.runtime_platform,
            "database_placement": guard.database_placement,
            "deployment_mode": guard.deployment_mode,
            "region": guard.region,
            "network_access_mode": guard.network_access_mode,
            "private_dns_mode": guard.private_dns_mode,
            "vnet": masked_vnet,
            "vnet_cidr": masked_vnet_cidr,
        },
        "scope": {
            "subscription": masked_sub,
            "tenant": masked_tenant,
            "resource_group": masked_rg,
            "resource_group_mode": rg_mode,
        },
        "permissions": perm_line,
        "toolchain": toolchain_summary,
        "execution": exec_summary_json,
        "failure_diagnosis": failure_diag_json,
        "events": masked_events,
        "execution_excerpt": exec_lines_out,
    });

    json!({
        "schema_version": "fdai.bootstrap-support-log.v1",
        "generated_at": generated_at,
        "masked": true,
        "masking_mode": "deterministic_session_pseudonym",
        "masking_stats": stats_json,
        "level_filter": level_filter,
        "has_errors": has_errors,
        "has_warnings": has_warnings,
        "entry_count": event_lines.len(),
        "exec_excerpt_lines": exec_lines_out.len(),
        "truncated": text_truncated,
        "text": text,
        "structured": structured,
    })
}

pub(super) async fn handle_setup_api_support_log(
    State(ctx): State<Arc<BootstrapContext>>,
    headers: HeaderMap,
    fdai_http_runtime::axum::extract::Query(q): fdai_http_runtime::axum::extract::Query<
        std::collections::BTreeMap<String, String>,
    >,
) -> Response {
    if let Err((status, code)) =
        check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode())
    {
        return json_resp(status, &json!({"error": code}));
    }
    let level_filter = q
        .get("level")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "all" | "info" | "warn" | "error"))
        .unwrap_or_else(|| String::from("all"));
    let Ok(guard) = ctx.session.read() else {
        return json_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "bootstrap_state_unavailable"}),
        );
    };
    let payload = build_bootstrap_support_log(&guard, &ctx.hub, &level_filter);
    json_resp(StatusCode::OK, &payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_log_masker_redacts_secrets_and_pseudonymizes_customer_identifiers_deterministically() {
        let sub_a = "11111111-2222-3333-4444-555555555555";
        let tenant_a = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
        let rg_a = "rg-contoso-prod-kr";
        let email_a = "ops.admin@contoso.example.com";

        let mut m1 = SupportLogMasker::new("session-salt-alpha");
        m1.register_identifier("sub", sub_a, "uuids");
        m1.register_identifier("tenant", tenant_a, "uuids");
        m1.register_identifier("rg", rg_a, "identifiers");
        m1.register_identifier("user", email_a, "emails");

        let line1 = m1.mask_line(&format!(
            "\x1b[31mERROR\x1b[0m sub={sub_a} tenant={tenant_a} rg={rg_a} user={email_a} host=contoso-pg.privatelink.postgres.database.azure.com ip=10.42.8.0/16 pub=203.0.113.45/32 local=127.0.0.1 api=https://management.azure.com/subscriptions/{sub_a}"
        ));
        assert!(!line1.contains(sub_a), "raw subscription UUID leaked: {line1}");
        assert!(!line1.contains(tenant_a), "raw tenant UUID leaked: {line1}");
        assert!(!line1.contains(rg_a), "raw resource group leaked: {line1}");
        assert!(!line1.contains("contoso"), "customer identifier leaked: {line1}");
        assert!(!line1.contains("10.42.8.0"), "private IP leaked: {line1}");
        assert!(!line1.contains("203.0.113.45"), "public IP leaked: {line1}");
        assert!(!line1.contains('\x1b'), "ANSI escape remained: {line1}");
        assert!(line1.contains(".privatelink.postgres.database.azure.com"), "Azure suffix should be preserved: {line1}");
        assert!(line1.contains("https://management.azure.com/"), "allowlisted Azure control plane host should stay readable: {line1}");
        assert!(line1.contains("127.0.0.1"), "loopback should stay readable: {line1}");
        assert!(line1.contains("/16"), "CIDR prefix length should be preserved: {line1}");
        assert!(line1.contains("priv10#"), "RFC1918 class prefix should be preserved: {line1}");
        assert!(line1.contains("pub-ip#"), "public IP marker expected: {line1}");

        // Deterministic correlation within the same session.
        let sub_tag_1 = m1.pseudonym("sub", sub_a);
        let line2 = m1.mask_line(&format!("retrying subscription {sub_a} in {rg_a}"));
        assert!(line2.contains(&sub_tag_1), "same session should map to same pseudonym: {line2}");

        // Different session salt produces a different pseudonym.
        let m2 = SupportLogMasker::new("session-salt-beta");
        assert_ne!(m1.pseudonym("sub", sub_a), m2.pseudonym("sub", sub_a));

        // Secret redaction: JWT, DB DSN credentials, PEM key, workstation home path.
        let sec = m1.mask_line(
            "Authorization: Bearer eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signature123 postgres://fdai:SuperSecret99@contoso.postgres.database.azure.com/db /home/alice/work",
        );
        assert!(!sec.contains("SuperSecret99"), "DB password leaked: {sec}");
        assert!(!sec.contains("signature123"), "JWT leaked: {sec}");
        assert!(!sec.contains("/home/alice/"), "home username leaked: {sec}");
        assert!(sec.contains("/home/[USER]/"), "home path should be anonymized: {sec}");
        assert_eq!(m1.mask_line("-----BEGIN RSA PRIVATE KEY-----"), "[REDACTED_PRIVATE_KEY]");
        assert!(m1.stats.secrets >= 3);
        assert!(m1.stats.total() >= 10);
    }

    #[test]
    fn compact_exec_excerpt_collapses_polling_noise_and_keeps_error_context() {
        // 1. Consecutive identical polling lines collapse into a single repeat summary.
        let mut short_raw = String::from("[stage:1] Creating network\n");
        for _ in 0..12 {
            short_raw.push_str("Waiting for deployment...\n");
        }
        short_raw.push_str("READY\n");
        let (short_excerpt, short_total, short_trunc) = extract_compact_exec_excerpt(&short_raw, 40, 4096);
        assert!(!short_trunc);
        assert_eq!(short_total, 4);
        assert!(short_excerpt.join("\n").contains("repeated 11x"));

        // 2. Long verbose logs preserve early high-signal error lines plus the final tail.
        let mut raw = String::new();
        raw.push_str("[stage:1] Creating network\n");
        raw.push_str("\x1b[31mERROR: AuthorizationFailed on roleAssignments\x1b[0m\n");
        for i in 0..80 {
            raw.push_str(&format!("verbose trace line {i}\n"));
        }
        raw.push_str("FINAL FAILURE: exit_code=1\n");

        let (excerpt, total_raw, truncated) = extract_compact_exec_excerpt(&raw, 40, 4096);
        assert!(truncated);
        assert!(total_raw < 100);
        let joined = excerpt.join("\n");
        assert!(joined.contains("AuthorizationFailed"), "early high-signal error should be preserved: {joined}");
        assert!(joined.contains("FINAL FAILURE: exit_code=1"), "tail failure line should be preserved: {joined}");
        assert!(!joined.contains('\x1b'));
    }

    #[tokio::test]
    async fn setup_api_support_log_returns_compact_masked_snapshot() {
        use crate::hub_routes::build_lifecycle_hub_router_with_state;
        use fdai_http_runtime::http_body_util::{BodyExt as _, Full};
        use fdai_http_runtime::hyper::body::Bytes;
        use fdai_http_runtime::hyper::Request as HyperRequest;
        use fdai_http_runtime::hyper_util::client::legacy::Client;
        use fdai_http_runtime::hyper_util::rt::TokioExecutor;

        let hub = LifecycleHubState::open_ephemeral("http://127.0.0.1:8022");
        let app = build_lifecycle_hub_router_with_state(hub);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });
        let origin = format!("http://127.0.0.1:{port}");
        let client = Client::builder(TokioExecutor::new()).build_http::<Full<Bytes>>();
        let send = |method: &'static str, path: &'static str, extra: Vec<(&'static str, String)>, body: Option<String>| {
            let c = client.clone();
            async move {
                let mut b = HyperRequest::builder()
                    .method(method)
                    .uri(format!("http://127.0.0.1:{port}{path}"));
                if body.is_some() {
                    b = b.header("content-type", "application/json");
                }
                for (k, v) in extra {
                    b = b.header(k, v);
                }
                let req = b.body(Full::new(Bytes::from(body.unwrap_or_default()))).unwrap();
                let resp = c.request(req).await.unwrap();
                let status = resp.status();
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
            }
        };

        let (st_code, status_json) = send("GET", "/setup/api/status", vec![], None).await;
        assert_eq!(st_code, StatusCode::OK);
        let csrf = status_json["csrf_token"].as_str().unwrap().to_string();
        assert!(status_json["log_summary"].is_object());

        let custom_rg = "rg-acme-secret-prod";
        let custom_vnet = "vnet-acme-core";
        let custom_cidr = "10.88.0.0/16";
        let custom_app_id = "99999999-8888-7777-6666-555555555555";
        let plan_body = json!({
            "action": "install",
            "payload": {
                "runtime_platform": "container-apps",
                "database_placement": "postgres-aca",
                "region": "koreacentral",
                "resource_group": custom_rg,
                "vnet_name": custom_vnet,
                "vnet_cidr": custom_cidr,
                "console_entra_app_id": custom_app_id
            }
        })
        .to_string();
        let (plan_code, _) = send(
            "POST",
            "/setup/api/actions",
            vec![("origin", origin.clone()), ("x-fdai-csrf", csrf.clone())],
            Some(plan_body),
        )
        .await;
        assert_eq!(plan_code, StatusCode::OK);

        let (log_code, log_json) = send("GET", "/setup/api/support-log?level=all", vec![], None).await;
        assert_eq!(log_code, StatusCode::OK);
        assert_eq!(log_json["schema_version"], "fdai.bootstrap-support-log.v1");
        assert_eq!(log_json["masked"], true);
        assert_eq!(log_json["masking_mode"], "deterministic_session_pseudonym");
        assert!(log_json["masking_stats"]["total"].as_u64().unwrap_or(0) >= 3);
        assert!(log_json["entry_count"].as_u64().unwrap_or(0) >= 1);

        let text = log_json["text"].as_str().unwrap();
        let structured_str = serde_json::to_string(&log_json["structured"]).unwrap();
        for raw_secret in [custom_rg, custom_vnet, "10.88.0.0", custom_app_id] {
            assert!(!text.contains(raw_secret), "raw identifier '{raw_secret}' leaked in text: {text}");
            assert!(!structured_str.contains(raw_secret), "raw identifier '{raw_secret}' leaked in structured JSON: {structured_str}");
        }
        assert!(text.contains("Prepared plan (console: container-apps + postgres-aca"), "plan event missing: {text}");
        assert!(text.contains("rg#"), "masked RG token missing: {text}");
        assert!(text.contains("vnet#"), "masked VNet token missing: {text}");
        assert!(text.contains("priv10#"), "masked CIDR token missing: {text}");
        assert!(text.contains("/16"), "CIDR prefix length should remain visible: {text}");

        let (err_code, err_json) = send("GET", "/setup/api/support-log?level=error", vec![], None).await;
        assert_eq!(err_code, StatusCode::OK);
        assert_eq!(err_json["level_filter"], "error");
        assert_eq!(err_json["entry_count"], 0);

        srv.abort();
    }
}
