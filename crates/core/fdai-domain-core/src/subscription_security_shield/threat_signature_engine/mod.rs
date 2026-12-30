// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Canonical Air-Gapped Pure-Rust Authoritative Threat Signature Engine (`fdai-domain-core`).
//!
//! Zero external dependencies, zero I/O, zero network calls.
//! Unifies 130+ deterministic threat detection rules sourced from authoritative security standards:
//! - OWASP Top 10 (2025), OWASP Core Rule Set (CRS), OWASP API Security Top 10
//! - CISA Known Exploited Vulnerabilities (KEV) Catalog (edge, web, server, appliance exploits)
//! - MITRE ATT&CK v18 Cloud Matrix (Azure / AWS / GCP / Entra ID / IAM / SaaS)
//! - Microsoft Threat Matrix for Kubernetes & CI/CD Supply Chain
//! - MITRE ATT&CK Enterprise + Sigma Community High-Confidence EDR / XDR / Ransomware / C2 Rules
//! - CISA / IETF Network & L3/L4/L7 Volumetric & Protocol DDoS Signatures
//! - OWASP Top 10 for LLM Applications (2025) & MITRE ATLAS Agentic AI / MCP / RAG Guards
//!
//! Consumed identically by `core-control-plane` (Heimdall/Vidar/Forseti Subscription Shield
//! collectors & gateway) and `console_rs` (`/api/v1/operations/threat-map*`) so zero detection
//! logic is fragmented or bypassed.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use serde_json::{json, Value};

pub mod indicator_digest;
mod rules_adcs_edr_rmm;
mod rules_cloud_iam_k8s;
mod rules_edr_ddos_ai;
mod rules_kev_edge_db;
mod rules_saas_net_ot_ai;
mod rules_web_api_kev;
#[cfg(test)]
mod tests;

pub const MAX_NORMALIZE_BYTES: usize = 8_192;
pub const MAX_MATCHES_PER_EVENT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThreatSurface {
    Any,
    L7WafHttp,
    CloudIam,
    KubernetesSupplyChain,
    EndpointEdrXdr,
    DdosVolumetric,
    AiLlmMcp,
}

impl ThreatSurface {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::L7WafHttp => "l7_waf_http",
            Self::CloudIam => "entra_identity",
            Self::KubernetesSupplyChain => "k8s_supply_chain",
            Self::EndpointEdrXdr => "defender_xdr",
            Self::DdosVolumetric => "ddos_volumetric",
            Self::AiLlmMcp => "ai_llm_mcp",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThreatCategory {
    Exploit,
    Malware,
    Phishing,
    Ddos,
}

impl ThreatCategory {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exploit => "exploit",
            Self::Malware => "malware",
            Self::Phishing => "phishing",
            Self::Ddos => "ddos",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThreatSeverity {
    Medium,
    High,
    Critical,
}

impl ThreatSeverity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
        }
    }

    #[must_use]
    pub const fn score_x100(self) -> u32 {
        match self {
            Self::Critical => 640,
            Self::High => 520,
            Self::Medium => 410,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefenseTier {
    T0,
    T1,
    T2,
}

impl DefenseTier {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::T0 => "T0",
            Self::T1 => "T1",
            Self::T2 => "T2",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AuthoritativeFramework {
    OwaspCrs,
    OwaspApi,
    CisaKev,
    MitreAttackCloud,
    MicrosoftK8sMatrix,
    MitreAttackEnterprise,
    CisaDdos,
    OwaspLlmAtlas,
}

impl AuthoritativeFramework {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OwaspCrs => "OWASP Top 10 / CRS",
            Self::OwaspApi => "OWASP API Security Top 10",
            Self::CisaKev => "CISA KEV Catalog",
            Self::MitreAttackCloud => "MITRE ATT&CK v18 Cloud",
            Self::MicrosoftK8sMatrix => "Microsoft K8s Threat Matrix / Supply Chain",
            Self::MitreAttackEnterprise => "MITRE ATT&CK Enterprise / Sigma EDR",
            Self::CisaDdos => "CISA / IETF DDoS & Protocol Abuse",
            Self::OwaspLlmAtlas => "OWASP LLM Top 10 (2025) / MITRE ATLAS",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThreatRuleSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub framework: AuthoritativeFramework,
    pub standard_ref: &'static str,
    pub mitre: &'static str,
    pub surface: ThreatSurface,
    pub category: ThreatCategory,
    pub severity: ThreatSeverity,
    pub tier: DefenseTier,
    pub owner_agent: &'static str,
    pub signal_kind: ActivitySignalKind,
    pub all_of: &'static [&'static str],
    pub any_of: &'static [&'static str],
    pub exclude_any: &'static [&'static str],
    #[cfg(test)]
    pub sample_trigger: &'static str,
}

impl ThreatRuleSpec {
    #[must_use]
    pub fn to_catalog_json(&self) -> Value {
        json!({
            "rule_id": self.id,
            "title": self.title,
            "framework": self.framework.as_str(),
            "standard_ref": self.standard_ref,
            "mitre": self.mitre,
            "surface": self.surface.as_str(),
            "category": self.category.as_str(),
            "severity": self.severity.as_str(),
            "tier": self.tier.as_str(),
            "owner_agent": self.owner_agent,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ThreatRuleMatch {
    pub rule: &'static ThreatRuleSpec,
    pub matched_excerpt: String,
}

impl ThreatRuleMatch {
    /// Converts a canonical rule match directly into FDAI's `SecurityActivitySignal` contract
    /// consumed by `core-control-plane` (Heimdall/Vidar/Forseti Subscription Shield).
    #[must_use]
    pub fn to_activity_signal(
        &self,
        signal_id: String,
        event_time_ms: i64,
        actor_id: &str,
        target_node_id: &str,
    ) -> SecurityActivitySignal {
        SecurityActivitySignal {
            signal_id,
            event_time_ms,
            actor_id: if actor_id.trim().is_empty() {
                String::from("unknown-actor")
            } else {
                actor_id.trim().to_string()
            },
            target_node_id: if target_node_id.trim().is_empty() {
                format!("surface:{}", self.rule.surface.as_str())
            } else {
                target_node_id.trim().to_string()
            },
            kind: self.rule.signal_kind,
            anomaly_score_x100: self.rule.severity.score_x100(),
            detail: format!(
                "[{}] {} ({} | {}) - {}",
                self.rule.id,
                self.rule.title,
                self.rule.standard_ref,
                self.rule.mitre,
                self.matched_excerpt
            )
            .replace('\u{2014}', "-"),
        }
    }
}

/// Returns slices over all authoritative threat detection rule banks.
#[must_use]
pub fn all_rule_banks() -> [&'static [ThreatRuleSpec]; 6] {
    [
        rules_web_api_kev::RULES_WEB_API_KEV,
        rules_kev_edge_db::RULES_KEV_EDGE_DB,
        rules_cloud_iam_k8s::RULES_CLOUD_IAM_K8S,
        rules_edr_ddos_ai::RULES_EDR_DDOS_AI,
        rules_adcs_edr_rmm::RULES_ADCS_EDR_RMM,
        rules_saas_net_ot_ai::RULES_SAAS_NET_OT_AI,
    ]
}

/// Returns total count of active deterministic threat detection rules.
#[must_use]
pub fn total_threat_rule_count() -> usize {
    all_rule_banks().iter().map(|b| b.len()).sum()
}

/// Returns structured summary metadata of the authoritative threat signature catalog.
#[must_use]
pub fn threat_catalog_summary_json() -> Value {
    let mut by_framework: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut by_surface: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut by_category: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut by_severity: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut total = 0_usize;

    for bank in all_rule_banks() {
        for r in bank {
            total += 1;
            *by_framework.entry(r.framework.as_str()).or_insert(0) += 1;
            *by_surface.entry(r.surface.as_str()).or_insert(0) += 1;
            *by_category.entry(r.category.as_str()).or_insert(0) += 1;
            *by_severity.entry(r.severity.as_str()).or_insert(0) += 1;
        }
    }

    json!({
        "engine": "fdai_pure_rust_threat_signature_engine_v2",
        "air_gapped_ready": true,
        "external_dependencies": 0,
        "total_rules": total,
        "by_framework": by_framework,
        "by_surface": by_surface,
        "by_category": by_category,
        "by_severity": by_severity,
    })
}

/// Returns the full rule catalog as JSON values (bounded, deterministic order).
#[must_use]
pub fn threat_catalog_rules_json() -> Vec<Value> {
    let mut out = Vec::with_capacity(total_threat_rule_count());
    for bank in all_rule_banks() {
        for r in bank {
            out.push(r.to_catalog_json());
        }
    }
    out
}

use fdai_contracts::digest::hex_nibble;

fn decode_percent_once(input: &str, max_len: usize, plus_to_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len().min(max_len));
    let mut i = 0;
    while i < bytes.len() && out.len() < max_len {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                let decoded = (hi << 4) | lo;
                if decoded == 0 {
                    out.push(b' ');
                } else {
                    out.push(decoded);
                }
                i += 3;
                continue;
            }
        }
        if plus_to_space && bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn normalize_threat_payload_slice(bounded: &str, plus_to_space: bool) -> String {
    let raw_bytes = bounded.as_bytes();
    let needs_decode =
        raw_bytes.contains(&b'%') || (plus_to_space && raw_bytes.contains(&b'+'));

    let decoded_owned: String;
    let src: &str = if needs_decode {
        let pass1 = decode_percent_once(bounded, MAX_NORMALIZE_BYTES, plus_to_space);
        decoded_owned = if pass1.as_bytes().contains(&b'%') {
            decode_percent_once(&pass1, MAX_NORMALIZE_BYTES, plus_to_space)
        } else {
            pass1
        };
        decoded_owned.as_str()
    } else {
        bounded
    };

    // Fast path: most events contain no SQL block comments `/*...*/`, so lowercase and collapse
    // whitespace in one single allocation.
    if !src.contains("/*") {
        let mut compact = String::with_capacity(src.len());
        let mut prev_ws = false;
        for ch in src.chars() {
            if ch.is_whitespace() || ch == '\0' {
                if !prev_ws {
                    compact.push(' ');
                    prev_ws = true;
                }
            } else {
                compact.push(ch.to_ascii_lowercase());
                prev_ws = false;
            }
        }
        return compact;
    }

    let low = src.to_ascii_lowercase();

    // Strip inline SQL block comments `/*...*/` used for WAF evasion (e.g. `UNION/**/SELECT`),
    // while unwrapping MySQL versioned executable comments `/*!50000UNION*/` so hidden keywords
    // remain visible to deterministic rules.
    let mut decommented = String::with_capacity(low.len());
    let mut rest = low.as_str();
    while let Some(start) = rest.find("/*") {
        decommented.push_str(&rest[..start]);
        decommented.push(' ');
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("*/") {
            let body = &after_open[..end];
            if let Some(ver_body) = body.strip_prefix('!') {
                let payload = ver_body.trim_start_matches(|c: char| c.is_ascii_digit());
                if !payload.is_empty() {
                    decommented.push_str(payload);
                    decommented.push(' ');
                }
            }
            rest = &after_open[end + 2..];
        } else {
            rest = after_open;
            break;
        }
    }
    decommented.push_str(rest);

    // Collapse runs of whitespace into single spaces for stable matching
    let mut compact = String::with_capacity(decommented.len());
    let mut prev_ws = false;
    for ch in decommented.chars() {
        if ch.is_whitespace() || ch == '\0' {
            if !prev_ws {
                compact.push(' ');
                prev_ws = true;
            }
        } else {
            compact.push(ch);
            prev_ws = false;
        }
    }
    compact
}

/// Returns `true` when `raw` contains a `'+'` outside ISO-8601 timezone offsets (`+09:00`,
/// `+00:00`, `+0530`) so URL form-encoded evasion (`union+select`) still gets a `plus_to_space`
/// pass without doubling normalization work on every timestamped JSON/Entra event.
#[inline]
fn has_non_timezone_plus(raw: &str) -> bool {
    let b = raw.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'+' {
            let is_tz_colon = i > 0
                && b[i - 1].is_ascii_digit()
                && i + 5 < b.len()
                && b[i + 1].is_ascii_digit()
                && b[i + 2].is_ascii_digit()
                && b[i + 3] == b':'
                && b[i + 4].is_ascii_digit()
                && b[i + 5].is_ascii_digit();
            let is_tz_compact = i > 0
                && b[i - 1].is_ascii_digit()
                && i + 4 < b.len()
                && b[i + 1].is_ascii_digit()
                && b[i + 2].is_ascii_digit()
                && b[i + 3].is_ascii_digit()
                && b[i + 4].is_ascii_digit()
                && (i + 5 == b.len() || !b[i + 5].is_ascii_alphanumeric());
            if !is_tz_colon && !is_tz_compact {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn normalize_threat_payload_inner(raw: &str, plus_to_space: bool) -> String {
    let bounded = if raw.len() > MAX_NORMALIZE_BYTES {
        &raw[..raw.floor_char_boundary(MAX_NORMALIZE_BYTES)]
    } else {
        raw
    };
    normalize_threat_payload_slice(bounded, plus_to_space)
}

fn normalize_threat_payload_tail(raw: &str, plus_to_space: bool) -> Option<String> {
    if raw.len() <= MAX_NORMALIZE_BYTES {
        return None;
    }
    let tail_start = raw.ceil_char_boundary(raw.len().saturating_sub(MAX_NORMALIZE_BYTES));
    Some(normalize_threat_payload_slice(&raw[tail_start..], plus_to_space))
}

/// Matches a rule token against normalized text. Supports an explicit `glob:prefix*suffix`
/// syntax (matching a single non-whitespace token segment) without colliding with literal `*`
/// characters in signatures such as `{{7*7}}` or `rbac:*`.
fn pattern_matches_norm(norm: &str, pat: &str) -> bool {
    if let Some(glob_spec) = pat.strip_prefix("glob:") {
        if let Some((prefix, suffix)) = glob_spec.split_once('*') {
            let mut search_from = 0_usize;
            while let Some(rel) = norm[search_from..].find(prefix) {
                let value_start = search_from + rel + prefix.len();
                let tail = &norm[value_start..];
                let token_end = tail
                    .find(|c: char| c.is_whitespace() || matches!(c, '&' | ';' | ',' | '"' | '\''))
                    .unwrap_or(tail.len());
                let candidate = &tail[..token_end];
                if candidate.ends_with(suffix) && candidate.len() > suffix.len() {
                    return true;
                }
                search_from = value_start;
            }
            return false;
        }
    }
    norm.contains(pat)
}

/// Bounded 2-pass URL decoding, lowercasing, inline SQL-comment stripping (`/**/` -> space),
/// and whitespace collapsing so obfuscated evasion payloads are caught deterministically.
#[must_use]
pub fn normalize_threat_payload(raw: &str) -> String {
    normalize_threat_payload_inner(raw, false)
}

fn rule_any_of_digests(rule_id: &str) -> &'static [indicator_digest::IndicatorDigest] {
    match rule_id {
        "SIGMA-EDR-RANSOM-001" => &[
            crate::indicator_digest!("vssadmin delete shadows"),
            crate::indicator_digest!("wbadmin delete catalog"),
            crate::indicator_digest!("bcdedit /set {default} recoveryenabled no"),
            crate::indicator_digest!("shadowcopy delete"),
        ],
        "SIGMA-EDR-RANSOM-002" => &[
            crate::indicator_digest!(".lockbit"),
            crate::indicator_digest!(".blackcat"),
            crate::indicator_digest!(".akira"),
        ],
        "SIGMA-EDR-CRED-003" => &[
            crate::indicator_digest!("comsvcs.dll minidump"),
            crate::indicator_digest!("procdump -ma lsass"),
            crate::indicator_digest!("sekurlsa::logonpasswords"),
            crate::indicator_digest!("mimikatz"),
        ],
        "SIGMA-EDR-CRED-004" => &[crate::indicator_digest!("lsadump::dcsync")],
        "SIGMA-EDR-CRED-005" => &[
            crate::indicator_digest!("rubeus kerberoast"),
            crate::indicator_digest!("impacket-getuserspns"),
        ],
        "SIGMA-EDR-PS-011" => &[
            crate::indicator_digest!("amsiinitfailed"),
            crate::indicator_digest!("downloadstring('http"),
        ],
        "SIGMA-EDR-EVAS-018" => &[
            crate::indicator_digest!("wevtutil cl security"),
            crate::indicator_digest!("set-mppreference -disablerealtimemonitoring"),
        ],
        "SIGMA-AD-BLOODHOUND-006" => &[
            crate::indicator_digest!("sharphound.exe"),
            crate::indicator_digest!("invoke-bloodhound"),
            crate::indicator_digest!("bloodhound-python"),
        ],
        "SIGMA-WIN-POTATO-015" => &[
            crate::indicator_digest!("godpotato"),
            crate::indicator_digest!("juicypotato"),
            crate::indicator_digest!("printspoofer"),
            crate::indicator_digest!("sweetpotato"),
            crate::indicator_digest!("efspotato"),
        ],
        "SIGMA-WIN-DEFEXCL-016" => &[
            crate::indicator_digest!("add-mppreference -exclusionpath"),
            crate::indicator_digest!("add-mppreference -exclusionprocess"),
            crate::indicator_digest!("add-mppreference -exclusionextension"),
        ],
        "NET-MITM-LLMNR-001" => &[
            crate::indicator_digest!("responder.py"),
            crate::indicator_digest!("inveigh.ps1"),
        ],
        "NET-SMB-RELAY-003" => &[
            crate::indicator_digest!("ntlmrelayx.py"),
            crate::indicator_digest!("impacket-ntlmrelayx"),
        ],
        _ => &[],
    }
}

const INDEX_BUCKETS: usize = 4096;
const MAX_INDEXED_RULES: usize = 512;

struct CompiledThreatIndex {
    rules: Vec<&'static ThreatRuleSpec>,
    digests: Vec<&'static [indicator_digest::IndicatorDigest]>,
    slot_bitset: [u64; INDEX_BUCKETS / 64],
    buckets: Vec<Vec<(u32, u16)>>,
    always_check: Vec<u16>,
}

impl CompiledThreatIndex {
    fn build() -> Self {
        let mut rules: Vec<&'static ThreatRuleSpec> = Vec::with_capacity(256);
        let mut digests: Vec<&'static [indicator_digest::IndicatorDigest]> = Vec::with_capacity(256);
        let mut slot_bitset = [0u64; INDEX_BUCKETS / 64];
        let mut buckets: Vec<Vec<(u32, u16)>> = (0..INDEX_BUCKETS).map(|_| Vec::new()).collect();
        let mut always_check: Vec<u16> = Vec::new();

        let insert_prefix = |mix: u32,
                             r_idx: u16,
                             slot_bitset: &mut [u64; INDEX_BUCKETS / 64],
                             buckets: &mut [Vec<(u32, u16)>]| {
            let slot = (mix >> 20) as usize;
            slot_bitset[slot >> 6] |= 1u64 << (slot & 63);
            let bucket = &mut buckets[slot];
            if !bucket.contains(&(mix, r_idx)) {
                bucket.push((mix, r_idx));
            }
        };

        let pattern_prefix4 = |pat: &str| -> Option<u32> {
            let core = if let Some(glob_spec) = pat.strip_prefix("glob:") {
                glob_spec.split_once('*').map(|(p, _)| p)?
            } else {
                pat
            };
            if core.len() >= 4 {
                Some(indicator_digest::prefix4_mix_of(core.as_bytes()))
            } else {
                None
            }
        };

        for bank in all_rule_banks() {
            for rule in bank {
                if rules.len() >= MAX_INDEXED_RULES {
                    break;
                }
                let r_idx = rules.len() as u16;
                let extra_digests = rule_any_of_digests(rule.id);
                rules.push(rule);
                digests.push(extra_digests);

                if !rule.all_of.is_empty() {
                    // Any single required `all_of` literal of length >= 4 suffices as a necessary anchor.
                    let anchor = rule
                        .all_of
                        .iter()
                        .filter_map(|p| pattern_prefix4(p).map(|m| (p.len(), m)))
                        .max_by_key(|(len, _)| *len);
                    if let Some((_, mix)) = anchor {
                        insert_prefix(mix, r_idx, &mut slot_bitset, &mut buckets);
                    } else {
                        always_check.push(r_idx);
                    }
                } else {
                    let mut all_indexed = true;
                    for pat in rule.any_of {
                        if let Some(mix) = pattern_prefix4(pat) {
                            insert_prefix(mix, r_idx, &mut slot_bitset, &mut buckets);
                        } else {
                            all_indexed = false;
                            break;
                        }
                    }
                    if all_indexed {
                        for d in extra_digests {
                            if d.len >= 4 {
                                insert_prefix(d.prefix4_mix, r_idx, &mut slot_bitset, &mut buckets);
                            } else {
                                all_indexed = false;
                                break;
                            }
                        }
                    }
                    if !all_indexed || (rule.any_of.is_empty() && extra_digests.is_empty()) {
                        always_check.push(r_idx);
                    }
                }
            }
        }

        Self {
            rules,
            digests,
            slot_bitset,
            buckets,
            always_check,
        }
    }

    fn collect_candidates(&self, norm: &str, cand_bits: &mut [u64; MAX_INDEXED_RULES / 64]) {
        let bytes = norm.as_bytes();
        if bytes.len() >= 4 {
            let mut w: u32 = ((bytes[0] as u32) << 16)
                | ((bytes[1] as u32) << 8)
                | (bytes[2] as u32);
            for &b in &bytes[3..] {
                w = (w << 8) | (b as u32);
                let mix = indicator_digest::mix_prefix4(w);
                let slot = (mix >> 20) as usize;
                if (self.slot_bitset[slot >> 6] & (1u64 << (slot & 63))) != 0 {
                    for &(entry_mix, r_idx) in &self.buckets[slot] {
                        if entry_mix == mix {
                            let ri = r_idx as usize;
                            cand_bits[ri >> 6] |= 1u64 << (ri & 63);
                        }
                    }
                }
            }
        }
        for &r_idx in &self.always_check {
            let ri = r_idx as usize;
            cand_bits[ri >> 6] |= 1u64 << (ri & 63);
        }
    }
}

static THREAT_INDEX: OnceLock<CompiledThreatIndex> = OnceLock::new();

fn threat_index() -> &'static CompiledThreatIndex {
    THREAT_INDEX.get_or_init(CompiledThreatIndex::build)
}

fn rule_matches_normalized_with_digests(
    rule: &ThreatRuleSpec,
    extra_digests: &'static [indicator_digest::IndicatorDigest],
    surface: ThreatSurface,
    norm: &str,
) -> bool {
    if surface != ThreatSurface::Any && rule.surface != ThreatSurface::Any && rule.surface != surface
    {
        return false;
    }
    for ex in rule.exclude_any {
        if pattern_matches_norm(norm, ex) {
            return false;
        }
    }
    for req in rule.all_of {
        if !pattern_matches_norm(norm, req) {
            return false;
        }
    }
    if rule.any_of.is_empty() && extra_digests.is_empty() {
        !rule.all_of.is_empty()
    } else {
        rule.any_of.iter().any(|tok| pattern_matches_norm(norm, tok))
            || indicator_digest::contains_any_digest(norm, extra_digests)
    }
}

/// Words of which at least one is in every text that a rule of `surface` matches, for choosing the rows
/// of a large log table where the rows are, instead of cutting the answer somewhere.
///
/// Only runs of letters and digits, because everything between them is escaped differently by each table.
/// Indicators that are stored as digests cannot be named here.
#[must_use]
pub fn threat_filter_words(surface: ThreatSurface) -> Vec<String> {
    let longest_run = |pattern: &str| {
        pattern
            .to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphanumeric())
            .max_by_key(|run| run.len())
            .map(String::from)
            .unwrap_or_default()
    };
    let mut words = BTreeSet::new();
    for rule in all_rule_banks().into_iter().flatten() {
        if surface != ThreatSurface::Any && rule.surface != ThreatSurface::Any && rule.surface != surface {
            continue;
        }
        let required = rule.all_of.iter().map(|p| longest_run(p)).max_by_key(String::len).unwrap_or_default();
        if required.len() >= 4 {
            words.insert(required);
        } else {
            words.extend(rule.any_of.iter().map(|p| longest_run(p)).filter(|w| w.len() >= 2));
        }
    }
    let all: Vec<String> = words.into_iter().collect();
    // A word that contains another one adds nothing.
    all.iter().filter(|w| !all.iter().any(|o| o != *w && w.contains(o.as_str()))).cloned().collect()
}

/// Evaluates raw telemetry text against the entire authoritative threat signature catalog,
/// scoped to `surface` (or `ThreatSurface::Any` for cross-surface deep inspection).
/// Returns matches sorted by severity (Critical > High > Medium) and capped to `MAX_MATCHES_PER_EVENT`.
#[must_use]
pub fn evaluate_threat_text(surface: ThreatSurface, raw_text: &str) -> Vec<ThreatRuleMatch> {
    if raw_text.trim().is_empty() {
        return Vec::new();
    }
    let idx = threat_index();
    let mut views: Vec<String> = Vec::with_capacity(4);
    views.push(normalize_threat_payload_inner(raw_text, false));
    if let Some(tail) = normalize_threat_payload_tail(raw_text, false) {
        views.push(tail);
    }
    if has_non_timezone_plus(raw_text) {
        views.push(normalize_threat_payload_inner(raw_text, true));
        if let Some(tail_plus) = normalize_threat_payload_tail(raw_text, true) {
            views.push(tail_plus);
        }
    }

    let mut cand_bits = [0u64; MAX_INDEXED_RULES / 64];
    for view in &views {
        idx.collect_candidates(view, &mut cand_bits);
    }

    let mut matches: Vec<ThreatRuleMatch> = Vec::new();
    let mut seen_ids: BTreeSet<&'static str> = BTreeSet::new();
    let mut excerpt_cache: Option<String> = None;

    for (word_idx, &word_val) in cand_bits.iter().enumerate() {
        let mut word = word_val;
        while word != 0 {
            let bit = word.trailing_zeros() as usize;
            word &= word - 1;
            let ri = word_idx * 64 + bit;
            if ri >= idx.rules.len() {
                break;
            }
            let rule = idx.rules[ri];
            if seen_ids.contains(rule.id) {
                continue;
            }
            let extra_digests = idx.digests[ri];
            let matched = views.iter().any(|view| {
                rule_matches_normalized_with_digests(rule, extra_digests, surface, view)
            });
            if matched {
                seen_ids.insert(rule.id);
                let excerpt = excerpt_cache
                    .get_or_insert_with(|| raw_text.trim().chars().take(180).collect())
                    .clone();
                matches.push(ThreatRuleMatch {
                    rule,
                    matched_excerpt: excerpt,
                });
            }
        }
    }

    matches.sort_by(|a, b| {
        b.rule
            .severity
            .cmp(&a.rule.severity)
            .then_with(|| a.rule.id.cmp(b.rule.id))
    });
    matches.truncate(MAX_MATCHES_PER_EVENT);
    matches
}
