// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Replaces names of the customer with aliases, before a diagnostic file leaves the installation.
//!
//! The same thing always gets the same alias, also in a later file of this installation, so a cause
//! can still be followed. An alias is keyed with a random value that stays in the database, so
//! nobody outside can test a guess. Known names come from the inventory. What only looks like a name
//! (`vm-web-01`, `db7`) is replaced too: a word too many is better than a name that gets out.

use fdai_http_runtime::ring::hmac;
use fdai_http_runtime::service_log::hide_secrets;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Kind {
    Subscription,
    Group,
    Resource,
    Person,
    Address,
    Host,
    Identifier,
    Other,
}

impl Kind {
    const fn prefix(self) -> &'static str {
        match self {
            Self::Subscription => "sub",
            Self::Group => "group",
            Self::Resource => "res",
            Self::Person => "user",
            Self::Address => "ip",
            Self::Host => "host",
            Self::Identifier => "id",
            Self::Other => "name",
        }
    }
}

/// Hosts that every installation uses. They name no customer.
const PUBLIC_HOSTS: &[&str] = &[
    "login.microsoftonline.com", "management.azure.com", "graph.microsoft.com", "api.loganalytics.io", "www.cisa.gov",
    "api.msrc.microsoft.com", "services.nvd.nist.gov", "prices.azure.com", "slack.com", "hub.msfdai.com", "mcr.microsoft.com",
    "vault.azure.net", "ossrdbms-aad.database.windows.net", "cognitiveservices.azure.com", "ai.azure.com",
];

/// Endings of Azure services. They say what a hidden host is.
const SERVICE_ENDINGS: &[&str] = &[
    ".postgres.database.azure.com", ".openai.azure.com", ".cognitiveservices.azure.com", ".services.ai.azure.com",
    ".vault.azure.net", ".blob.core.windows.net", ".azurecontainerapps.io", ".azmk8s.io", ".azurecr.io",
    ".azurewebsites.net", ".logic.azure.com", ".documents.azure.com", ".search.windows.net",
];

const HOST_ENDINGS: &[&str] = &[
    "com", "net", "org", "io", "gov", "edu", "dev", "app", "cloud", "local", "internal", "corp", "lan", "home", "info", "biz",
    "kr", "jp", "cn", "us", "uk", "eu", "de", "fr", "ms", "ai", "co", "me", "tech", "site", "online", "intra",
];

/// Words that a resource may be named after and that every log contains. Hiding them would hide the log.
const COMMON: &[&str] = &[
    "admin", "agent", "agents", "alert", "alerts", "api", "app", "azure", "backup", "cache", "cluster", "console", "container",
    "core", "data", "database", "default", "demo", "dev", "error", "event", "events", "failed", "fdai", "firewall", "function",
    "gateway", "global", "group", "host", "http", "https", "hub", "identity", "image", "info", "job", "jobs", "key", "log", "logs",
    "main", "managed", "master", "metrics", "model", "monitor", "monitoring", "network", "node", "nodes", "operator", "policy",
    "pool", "postgres", "private", "prod", "production", "public", "queue", "registry", "request", "resource", "role", "root",
    "rule", "rules", "scope", "security", "server", "service", "settings", "stage", "staging", "state", "status", "storage",
    "subnet", "subscription", "system", "table", "teams", "test", "token", "user", "value", "vault", "web", "worker", "workspace",
];

/// Words with a hyphen or a digit that belong to FDAI or to a protocol.
const OWN_WORDS: &[&str] = &[
    "alert-delivery", "azure-inventory-observer", "azure-log-observer", "azure-inventory", "client-side", "console-web",
    "control-plane", "core-control-plane", "event-bus", "finding-delivery", "log-analytics", "observation-campaign",
    "operational-alert", "operator-service", "outbound-path", "read-only", "resource-graph", "resource-group", "retry-after",
    "service-health", "resource-health", "activity-log", "temporal-causal", "time-out", "timed-out", "background-tasks",
    "h1", "h2", "http1", "http2", "ipv4", "ipv6", "k8s", "oauth2", "sha256", "tls1", "utf8", "utf-8", "x509", "t0", "t1", "t2", "v1", "v2", "v3",
];

pub(super) struct Aliases {
    key: hmac::Key,
    /// Lowercase name, its kind and what the alias is made of.
    names: HashMap<String, (Kind, String)>,
    /// Names that a word cannot hold, the longest first.
    phrases: Vec<String>,
    own_words: HashSet<String>,
    seen: BTreeMap<Kind, BTreeSet<String>>,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@' | '…' | '#')
}

impl Aliases {
    pub(super) fn new(salt: &[u8]) -> Self {
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, salt),
            names: HashMap::new(),
            phrases: Vec::new(),
            own_words: OWN_WORDS.iter().map(|w| (*w).to_string()).collect(),
            seen: BTreeMap::new(),
        }
    }

    /// Words of FDAI itself, such as the id of a service.
    pub(super) fn know(&mut self, word: &str) {
        self.own_words.insert(word.to_ascii_lowercase());
    }

    /// `same_as` gives several names of one thing one alias, such as the ID and the name of a subscription.
    pub(super) fn add(&mut self, kind: Kind, name: &str, same_as: &str) {
        let low = name.trim().to_lowercase();
        if low.chars().count() < 3 || COMMON.contains(&low.as_str()) || (kind != Kind::Subscription && low.bytes().all(|b| b.is_ascii_digit())) {
            return;
        }
        if !low.chars().all(is_word) || low.contains([':', '@']) {
            self.phrases.push(low.clone());
        }
        self.names.entry(low).or_insert_with(|| (kind, same_as.to_lowercase()));
    }

    /// Call it after the last `add`.
    pub(super) fn ready(&mut self) {
        self.phrases.sort_unstable_by_key(|p| std::cmp::Reverse(p.len()));
        self.phrases.dedup();
    }

    fn alias(&self, kind: Kind, of: &str) -> String {
        let tag = hmac::sign(&self.key, format!("{}:{}", kind.prefix(), of.to_lowercase()).as_bytes());
        let hex: String = tag.as_ref().iter().take(4).map(|b| format!("{b:02x}")).collect();
        format!("{}#{hex}", kind.prefix())
    }

    fn hide(&mut self, kind: Kind, of: &str) -> String {
        let alias = self.alias(kind, of);
        self.seen.entry(kind).or_default().insert(alias.clone());
        alias
    }

    /// How many different things of each kind were replaced.
    pub(super) fn counts(&self) -> impl Iterator<Item = (Kind, usize)> + '_ {
        self.seen.iter().map(|(kind, found)| (*kind, found.len()))
    }

    /// The names behind an alias. Only the installation itself can answer this.
    pub(super) fn names_of(&self, alias: &str) -> Vec<&str> {
        let wanted = alias.trim().to_ascii_lowercase();
        let mut found: Vec<&str> =
            self.names.iter().filter(|(_, (kind, of))| self.alias(*kind, of) == wanted).map(|(name, _)| name.as_str()).collect();
        found.sort_unstable();
        found
    }

    pub(super) fn text(&mut self, raw: &str) -> String {
        let clean = self.replace_phrases(&hide_secrets(raw));
        let mut out = String::with_capacity(clean.len());
        // The paths of FDAI's own API are no names. Every other path is.
        let own_request = is_own_request(&clean);
        let mut own_path = false;
        let mut rest = clean.as_str();
        while let Some(first) = rest.chars().next() {
            if is_word(first) {
                let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
                let (word, after) = rest.split_at(end);
                let hidden = self.word(word, own_path);
                out.push_str(&hidden);
                rest = after;
            } else {
                own_path = first == '/' && (own_path || own_request || rest.starts_with("/api/v1/"));
                out.push(first);
                rest = rest.get(first.len_utf8()..).unwrap_or_default();
            }
        }
        out
    }

    fn replace_phrases(&mut self, raw: &str) -> String {
        let mut text = raw.to_string();
        for index in 0..self.phrases.len() {
            let low = text.to_lowercase();
            // A character that changes its length in lower case would move every position behind it.
            if low.len() != text.len() || !low.contains(&self.phrases[index]) {
                continue;
            }
            let phrase = self.phrases[index].clone();
            let Some((kind, of)) = self.names.get(&phrase).cloned() else { continue };
            let alias = self.hide(kind, &of);
            let mut next = String::with_capacity(text.len());
            let mut from = 0;
            while let Some(found) = low.get(from..).and_then(|rest| rest.find(&phrase)) {
                next.push_str(&text[from..from + found]);
                next.push_str(&alias);
                from += found + phrase.len();
            }
            next.push_str(&text[from..]);
            text = next;
        }
        text
    }

    fn word(&mut self, word: &str, own_path: bool) -> String {
        // Punctuation around a word is no part of it.
        let start = word.find(|c: char| c.is_alphanumeric()).unwrap_or(word.len());
        let (before, word) = word.split_at(start);
        let end = word.trim_end_matches(['.', ':', '-', '_', '@', '#']).len();
        let (word, after) = word.split_at(end);
        format!("{before}{}{after}", self.bare_word(word, own_path))
    }

    fn bare_word(&mut self, word: &str, own_path: bool) -> String {
        if word.is_empty() || is_alias(word) {
            return word.to_string();
        }
        let low = word.to_lowercase();
        if let Some((kind, of)) = self.names.get(&low).cloned() {
            return self.hide(kind, &of);
        }
        if let Some(first) = identifier_start(&low) {
            let known = self.names.get(first).cloned();
            let (kind, of) = known.unwrap_or_else(|| (Kind::Identifier, first.to_string()));
            return self.hide(kind, &of);
        }
        if word.contains('@') {
            return self.hide(Kind::Person, &low);
        }
        if low.parse::<Ipv6Addr>().is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified()) {
            return self.hide(Kind::Address, &low);
        }
        let (host, port) = match word.split_once(':') {
            Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => (host, format!(":{port}")),
            _ => (word, String::new()),
        };
        if let Ok(ip) = host.parse::<Ipv4Addr>() {
            let shown = if ip.is_loopback() || ip.is_unspecified() { host.to_string() } else { self.hide(Kind::Address, host) };
            return format!("{shown}{port}");
        }
        if let Some(hidden) = self.host(&host.to_lowercase()) {
            return format!("{hidden}{port}");
        }
        // Parts of a key or of a module path are judged one by one.
        if let Some(at) = word.find([':', '.', '#', '…']) {
            let mark = word[at..].chars().next().unwrap_or(':');
            let (left, right) = (&word[..at], &word[at + mark.len_utf8()..]);
            if !is_number_like(word) {
                return format!("{}{mark}{}", self.bare_word(left, own_path), self.word(right, own_path));
            }
        }
        // Azure names the group of a cluster `MC_<group>_<cluster>_<region>`.
        if low.starts_with("mc_") || (low.contains('_') && low.split('_').any(|part| self.names.contains_key(part))) {
            return self.hide(Kind::Other, &low);
        }
        let keep = self.own_words.contains(&low) || (own_path && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')) || is_plain(word);
        if keep { word.to_string() } else { self.hide(Kind::Other, &low) }
    }

    fn host(&mut self, host: &str) -> Option<String> {
        if PUBLIC_HOSTS.contains(&host) {
            return Some(host.to_string());
        }
        let (name, ending) = host.rsplit_once('.')?;
        // `Microsoft.App` is a resource type of Azure.
        if name == "microsoft" && !matches!(ending, "com" | "net") {
            return Some(host.to_string());
        }
        if !HOST_ENDINGS.contains(&ending) {
            return None;
        }
        let service = SERVICE_ENDINGS.iter().find(|end| host.ends_with(**end)).copied().unwrap_or_default();
        Some(format!("{}{service}", self.hide(Kind::Host, host)))
    }

    /// Every text inside `value`. The names of the fields are FDAI's own.
    pub(super) fn json(&mut self, value: &mut Value) {
        match value {
            Value::String(raw) => *raw = self.text(raw),
            Value::Array(items) => items.iter_mut().for_each(|item| self.json(item)),
            Value::Object(fields) => fields.values_mut().for_each(|item| self.json(item)),
            _ => {}
        }
    }
}

/// The line that a service of FDAI writes for a request to itself (`GET /views/apps status=503 ms=2`).
fn is_own_request(line: &str) -> bool {
    let known_method = line.split_once(" /").is_some_and(|(method, _)| matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE"));
    known_method && line.contains(" status=") && !line.to_lowercase().contains("/subscriptions/")
}

fn is_alias(word: &str) -> bool {
    word.split_once('#').is_some_and(|(kind, hex)| {
        kind.bytes().all(|b| b.is_ascii_lowercase()) && hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// The first eight characters of a whole or shortened identifier (`01234567-89ab-…`, `01234567…`).
fn identifier_start(low: &str) -> Option<&str> {
    let first = low.get(..8).filter(|f| f.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let rest = low.get(8..)?;
    let whole = rest.len() == 28
        && rest.bytes().enumerate().all(|(n, b)| if matches!(n, 0 | 5 | 10 | 15) { b == b'-' } else { b.is_ascii_hexdigit() });
    (whole || rest == "…").then_some(first)
}

/// `12`, `0.7.5`, `12:04:55`, `30s`, `1.5ms`, `2026-12-29T01:12:04Z`.
fn is_number_like(word: &str) -> bool {
    let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = word.len() - digits.len();
    let date = word.len() >= 10 && word.get(4..5) == Some("-") && word.get(7..8) == Some("-");
    (unit <= 3 && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b':')))
        || (date && word.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b':' | b'.' | b'T' | b'Z')))
}

/// Words that name nothing: only letters, numbers with a unit, words joined by an underscore, and
/// error codes of Azure and PostgreSQL.
fn is_plain(word: &str) -> bool {
    let letters = word.chars().all(|c| c.is_alphabetic() || c == '_');
    let azure_error = word.strip_prefix("AADSTS").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    let sql_state = word.len() == 5
        && word.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
        && word.bytes().filter(u8::is_ascii_digit).count() >= 3
        && word.starts_with(|c: char| c.is_ascii_digit());
    letters || is_number_like(word) || azure_error || sql_state
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB: &str = "00000000-0000-4000-8000-000000000001";

    fn aliases() -> Aliases {
        let mut a = Aliases::new(b"salt");
        a.add(Kind::Subscription, "00000000", "scope-0123456789abcdef");
        a.add(Kind::Subscription, "scope-0123456789abcdef", "scope-0123456789abcdef");
        a.add(Kind::Subscription, "Example Payments", "scope-0123456789abcdef");
        a.add(Kind::Resource, "contoso", "contoso");
        a.add(Kind::Resource, "예제 서버", "예제 서버");
        a.add(Kind::Resource, "default", "default");
        a.ready();
        a
    }

    #[test]
    fn one_subscription_has_one_alias_in_every_spelling() {
        let mut a = aliases();
        let expected = a.text("scope-0123456789abcdef");
        assert!(expected.starts_with("sub#"), "{expected}");
        for spelling in [SUB, &SUB.to_uppercase(), "00000000…", "example payments"] {
            assert_eq!(a.text(spelling), expected, "{spelling}");
        }
        assert_eq!(a.text(&format!("/subscriptions/{SUB}/resourceGroups/rg-x1")).matches(&expected).count(), 1);
        assert_eq!(a.names_of(&expected), ["00000000", "example payments", "scope-0123456789abcdef"]);
        assert_eq!(a.counts().find(|c| c.0 == Kind::Subscription).map(|c| c.1), Some(1));
    }

    #[test]
    fn nothing_that_names_the_customer_is_left() {
        let mut a = aliases();
        let raw = "GET https://contoso-api.example.co.kr:8443/shop from 10.1.2.3:443 and fd12:3456::9 by kim@example.com \
                   vm-web-01 WEB01 vm-prod-main contoso CONTOSO: 예제 서버 kv-shop.vault.azure.net \
                   11111111-1111-1111-1111-111111111111 settings:iam:user:kimlee77.onmicrosoft.com password=Abc123 pvc_db7 MC_shop_front_koreacentral old_contoso_copy";
        let hidden = a.text(raw);
        for name in ["contoso", "CONTOSO", "example", "10.1.2.3", "fd12", "kim", "vm-", "WEB01", "예제", "kv-shop", "11111111", "Abc123", "db7", "onmicrosoft", "koreacentral"] {
            assert!(!hidden.contains(name), "{name} in {hidden}");
        }
        assert!(hidden.contains(".vault.azure.net") && hidden.contains(":8443"), "{hidden}");
    }

    #[test]
    fn what_explains_an_error_stays() {
        let mut a = aliases();
        for line in [
            "panicked at services_rs/core/src/store.rs:312: called unwrap on a None value",
            "GET /api/v1/settings/service-log status=502 ms=20",
            "cycle=12 timed out after 30s, retry in 1.5s, at 2026-12-29T01:12:04Z",
            "AADSTS50011 (HTTP 400) WorkflowTriggerIsNotEnabled state=default",
            "postgres error 42P01: relation service_log does not exist",
            "azure-log-observer: management.azure.com answered 429 version 0.7.5",
            "127.0.0.1:8014 is unreachable",
            "GET /views/workflow-apps status=503 ms=2",
            "The Resource 'microsoft.app/containerapps' was not found",
        ] {
            assert_eq!(a.text(line), line);
        }
        assert_eq!(a.counts().count(), 0);
    }

    #[test]
    fn a_path_of_azure_is_no_path_of_fdai() {
        let hidden = aliases().text(&format!("GET /subscriptions/{SUB}/resourceGroups/shop-front status=403"));
        assert!(!hidden.contains("shop-front") && !hidden.contains(SUB), "{hidden}");
        assert!(!aliases().text("GET /items/contoso status=500").contains("contoso"));
    }

    #[test]
    fn hiding_twice_changes_nothing_and_another_installation_has_other_aliases() {
        let mut a = aliases();
        let once = a.text("vm-web-01 on 10.0.0.4 of kim@example.com");
        assert_eq!(a.text(&once), once);
        assert_ne!(Aliases::new(b"other").text("vm-web-01"), Aliases::new(b"salt").text("vm-web-01"));
    }
}
