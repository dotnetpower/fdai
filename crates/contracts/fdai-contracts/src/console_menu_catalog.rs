//! Single source of truth for FDAI Console v4 menus, canonical paths, and Release Hub Stencil editions.
//!
//! Backed directly by `config/console-menu-catalog.json` via `include_str!` so `fdai-console-v4`,
//! `fdai-release-hub`, `fdai-xtask`, and deployment scripts never drift when menus change.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

pub const CONSOLE_MENU_CATALOG_SCHEMA: &str = "fdai.console-menu-catalog.v1";
pub const SUBSCRIPTION_MODE_EDITION_TRACK: &str = "edition-track";
pub const SUBSCRIPTION_MODE_PINNED_CUSTOM: &str = "pinned-custom-panels";
pub const DELIVERY_MODEL_SINGLE_TRAIN_OVERLAY: &str = "single-engine-train-with-stencil-overlay";
pub const UPGRADE_STRATEGY_ROLL_FORWARD: &str = "roll-forward";
pub const OFFLINE_KIT_ASSEMBLY_ON_DEMAND: &str = "on-demand";
pub const EDITION_LITE_ID: &str = "lite-observe-alert";
pub const EDITION_STANDARD_ID: &str = "standard-sre";
pub const EDITION_ENTERPRISE_ID: &str = "full-enterprise";
pub const ROLE_SRE_AGENT_ID: &str = "role-sre-agent";
pub const ROLE_CHANGE_MANAGEMENT_ID: &str = "role-change-management";
pub const ROLE_SECURITY_WATCH_ID: &str = "role-security-watch";
pub const ROLE_FINOPS_COST_ID: &str = "role-finops-cost";

const RAW_CATALOG_JSON: &str = include_str!("../../../../config/console-menu-catalog.json");

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsoleDomainEntry {
    pub id: String,
    pub route: String,
    pub default_panel: String,
    pub label: String,
    pub label_ko: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsolePanelEntry {
    pub id: String,
    pub path: String,
    pub group: String,
    pub label: String,
    pub label_ko: String,
    pub locked: bool,
    pub edition_tier: String,
    pub workloads: Vec<String>,
    pub loops: Vec<String>,
    pub addons: Vec<String>,
    pub features: Vec<String>,
    #[serde(default)]
    pub requires_panels: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsoleEditionTemplate {
    pub id: String,
    pub category: String,
    pub title: String,
    pub title_ko: String,
    pub description: String,
    pub description_ko: String,
    pub topology_profile: String,
    pub workloads: Vec<String>,
    pub jobs: Vec<String>,
    pub loops: Vec<String>,
    pub addons: Vec<String>,
    pub panels: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsoleMenuCatalog {
    pub schema_version: String,
    pub locked_panels: Vec<String>,
    /// Legacy or renamed panel IDs mapped to their current canonical panel ID for upgrade safety.
    #[serde(default)]
    pub panel_aliases: BTreeMap<String, String>,
    /// Retired panel IDs that are safely dropped (fail-closed) rather than aborting upgrades.
    #[serde(default)]
    pub deprecated_panels: Vec<String>,
    pub domains: Vec<ConsoleDomainEntry>,
    pub panels: Vec<ConsolePanelEntry>,
    #[serde(default)]
    pub edition_templates: Vec<ConsoleEditionTemplate>,
}

/// Outcome of normalizing raw panel identifiers against the active catalog + alias/deprecation maps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CanonicalizedPanels {
    pub resolved: BTreeSet<String>,
    pub migrated_aliases: Vec<(String, String)>,
    pub dropped_deprecated: Vec<String>,
    pub unknown: Vec<String>,
}

static CATALOG_CACHE: OnceLock<ConsoleMenuCatalog> = OnceLock::new();

#[must_use]
pub fn console_menu_catalog() -> &'static ConsoleMenuCatalog {
    CATALOG_CACHE.get_or_init(|| {
        serde_json::from_str::<ConsoleMenuCatalog>(RAW_CATALOG_JSON)
            .expect("config/console-menu-catalog.json must be valid JSON")
    })
}

#[must_use]
pub fn all_catalog_panel_ids() -> Vec<&'static str> {
    console_menu_catalog()
        .panels
        .iter()
        .map(|p| p.id.as_str())
        .collect()
}

#[must_use]
pub fn locked_catalog_panel_ids() -> Vec<&'static str> {
    console_menu_catalog()
        .locked_panels
        .iter()
        .map(String::as_str)
        .collect()
}

#[must_use]
pub fn edition_templates() -> &'static [ConsoleEditionTemplate] {
    &console_menu_catalog().edition_templates
}

#[must_use]
pub fn find_edition_template(id: &str) -> Option<&'static ConsoleEditionTemplate> {
    let normalized = normalize_edition_id(id).unwrap_or(id.trim());
    edition_templates().iter().find(|t| t.id == normalized)
}

/// Normalizes short edition/role aliases onto canonical Stencil IDs.
#[must_use]
pub fn normalize_edition_id(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "lite" | "lite-observe-alert" => Some(EDITION_LITE_ID),
        "standard" | "standard-sre" => Some(EDITION_STANDARD_ID),
        "enterprise" | "full" | "full-enterprise" => Some(EDITION_ENTERPRISE_ID),
        "sre" | "sre-agent" | "role-sre-agent" => Some(ROLE_SRE_AGENT_ID),
        "change" | "change-management" | "role-change-management" => {
            Some(ROLE_CHANGE_MANAGEMENT_ID)
        }
        "security" | "security-watch" | "role-security-watch" => Some(ROLE_SECURITY_WATCH_ID),
        "finops" | "finops-cost" | "cost" | "role-finops-cost" => Some(ROLE_FINOPS_COST_ID),
        _ => None,
    }
}

/// Returns the sorted panel IDs included in a canonical tier or role-based template.
#[must_use]
pub fn panel_ids_for_edition(edition_id: &str) -> Option<Vec<&'static str>> {
    let canonical = normalize_edition_id(edition_id)?;
    if let Some(tpl) = edition_templates().iter().find(|t| t.id == canonical) {
        let mut ids: Vec<&'static str> = tpl.panels.iter().map(String::as_str).collect();
        ids.sort_unstable();
        ids.dedup();
        return Some(ids);
    }
    let max_rank: u8 = match canonical {
        EDITION_LITE_ID => 0,
        EDITION_STANDARD_ID => 1,
        EDITION_ENTERPRISE_ID => 2,
        _ => return None,
    };
    let mut ids: Vec<&'static str> = console_menu_catalog()
        .panels
        .iter()
        .filter(|p| tier_rank(&p.edition_tier) <= max_rank)
        .map(|p| p.id.as_str())
        .collect();
    ids.sort_unstable();
    Some(ids)
}

/// Computes the transitive closure of `requires_panels` + locked core panels for a panel selection.
#[must_use]
pub fn resolve_required_panels(selected: &BTreeSet<String>) -> BTreeSet<String> {
    let cat = console_menu_catalog();
    let mut out = selected.clone();
    for locked in &cat.locked_panels {
        out.insert(locked.clone());
    }
    loop {
        let before = out.len();
        let snapshot: Vec<String> = out.iter().cloned().collect();
        for pid in snapshot {
            if let Some(entry) = cat.panels.iter().find(|p| p.id == pid) {
                for req in &entry.requires_panels {
                    out.insert(req.clone());
                }
            }
        }
        if out.len() == before {
            break;
        }
    }
    out
}

#[must_use]
pub fn lite_panel_id_set() -> BTreeSet<String> {
    panel_ids_for_edition(EDITION_LITE_ID)
        .unwrap_or_default()
        .into_iter()
        .map(String::from)
        .collect()
}

/// Returns `true` iff every enabled panel is inside the canonical Lite (`lite-observe-alert`) panel
/// allowlist. Prevents spoofing `FDAI_STENCIL_ID=lite-observe-alert` while enabling Standard/Enterprise panels.
#[must_use]
pub fn is_panel_set_within_lite(enabled: &BTreeSet<String>) -> bool {
    if enabled.is_empty() {
        return false;
    }
    let lite = lite_panel_id_set();
    enabled.is_subset(&lite)
}

/// Returns whether a Stencil ID follows a canonical edition/role track (`edition-track`, auto-syncing
/// newly added edition menus on engine upgrades) or pins an explicit custom set (`pinned-custom-panels`,
/// keeping newly added menus fail-closed until explicitly opted in).
#[must_use]
pub fn subscription_mode_for_stencil(stencil_id: &str) -> &'static str {
    if normalize_edition_id(stencil_id).is_some() {
        SUBSCRIPTION_MODE_EDITION_TRACK
    } else {
        SUBSCRIPTION_MODE_PINNED_CUSTOM
    }
}

/// Canonicalizes panel IDs using explicit valid, alias, and deprecated tables (pure helper).
#[must_use]
pub fn canonicalize_panel_ids_with_tables<'a>(
    raw_ids: impl IntoIterator<Item = &'a str>,
    valid: &BTreeSet<&str>,
    aliases: &BTreeMap<String, String>,
    deprecated: &BTreeSet<&str>,
) -> CanonicalizedPanels {
    let mut out = CanonicalizedPanels::default();
    let mut seen_migrated = BTreeSet::new();
    let mut seen_dropped = BTreeSet::new();
    let mut seen_unknown = BTreeSet::new();
    for raw in raw_ids {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        if valid.contains(tok) {
            out.resolved.insert(tok.to_string());
        } else if let Some(target) = aliases.get(tok) {
            if valid.contains(target.as_str()) {
                out.resolved.insert(target.clone());
                if seen_migrated.insert(tok.to_string()) {
                    out.migrated_aliases.push((tok.to_string(), target.clone()));
                }
            } else if seen_unknown.insert(tok.to_string()) {
                out.unknown.push(tok.to_string());
            }
        } else if deprecated.contains(tok) {
            if seen_dropped.insert(tok.to_string()) {
                out.dropped_deprecated.push(tok.to_string());
            }
        } else if seen_unknown.insert(tok.to_string()) {
            out.unknown.push(tok.to_string());
        }
    }
    out
}

/// Canonicalizes panel IDs against the committed SSOT `config/console-menu-catalog.json`.
#[must_use]
pub fn canonicalize_panel_ids<'a>(
    raw_ids: impl IntoIterator<Item = &'a str>,
) -> CanonicalizedPanels {
    let cat = console_menu_catalog();
    let valid: BTreeSet<&str> = cat.panels.iter().map(|p| p.id.as_str()).collect();
    let deprecated: BTreeSet<&str> = cat.deprecated_panels.iter().map(String::as_str).collect();
    canonicalize_panel_ids_with_tables(raw_ids, &valid, &cat.panel_aliases, &deprecated)
}

/// Structural diff between two panel sets (e.g., two Stencil profiles or edition tiers).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PanelSetDiff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub common_count: usize,
}

/// Parsed Stencil profile document accepted by Console v4 (`FDAI_STENCIL_PROFILE_FILE`),
/// Release Hub, and CLI tools.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedStencilProfile {
    pub stencil_id: String,
    pub enabled_panel_ids: Vec<String>,
    pub subscription_mode: String,
    pub topology_profile: Option<String>,
}

/// Validates a Stencil identifier slug (`[a-z][a-z0-9-]{0,62}`) without shell metacharacters.
#[must_use]
pub fn is_valid_stencil_slug(raw: &str) -> bool {
    let b = raw.as_bytes();
    !b.is_empty()
        && b.len() <= 63
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// Computes deterministic added/removed/common panel differences between `from` and `to`.
#[must_use]
pub fn diff_panel_sets(from: &BTreeSet<String>, to: &BTreeSet<String>) -> PanelSetDiff {
    let added: Vec<String> = to.difference(from).cloned().collect();
    let removed: Vec<String> = from.difference(to).cloned().collect();
    let common_count = from.intersection(to).count();
    PanelSetDiff {
        added,
        removed,
        common_count,
    }
}

/// Renders shell-safe `.env` export lines for a validated Stencil overlay (rejects metacharacters).
pub fn render_stencil_env_exports(
    stencil_id: &str,
    enabled_panels: &BTreeSet<String>,
) -> Result<String, String> {
    if !is_valid_stencil_slug(stencil_id) {
        return Err(format!("Invalid stencil_id slug: '{stencil_id}'"));
    }
    let cat = console_menu_catalog();
    let valid: BTreeSet<&str> = cat.panels.iter().map(|p| p.id.as_str()).collect();
    if enabled_panels.is_empty() {
        return Err(String::from("enabled_panels must not be empty"));
    }
    for pid in enabled_panels {
        if !valid.contains(pid.as_str()) {
            return Err(format!("Unknown panel id in env export: '{pid}'"));
        }
    }
    let mut all_panels: Vec<&str> = cat.panels.iter().map(|p| p.id.as_str()).collect();
    all_panels.sort_unstable();
    let disabled: Vec<&str> = all_panels
        .into_iter()
        .filter(|pid| !enabled_panels.contains(*pid))
        .collect();
    let enabled_csv: Vec<&str> = enabled_panels.iter().map(String::as_str).collect();
    let sub_mode = subscription_mode_for_stencil(stencil_id);
    let watermark_free = is_panel_set_within_lite(enabled_panels);
    let mut lines = vec![
        format!("# FDAI Stencil Overlay ({stencil_id})"),
        format!("# subscription_mode={sub_mode} watermark_free_lite={watermark_free}"),
        format!("FDAI_STENCIL_ID='{stencil_id}'"),
        format!("FDAI_STENCIL_ENABLED_PANELS='{}'", enabled_csv.join(",")),
        format!("FDAI_STENCIL_DISABLED_PANELS='{}'", disabled.join(",")),
        String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS='1'"),
    ];
    if let Some(canonical_ed) = normalize_edition_id(stencil_id) {
        lines.push(format!("FDAI_STENCIL_EDITION='{canonical_ed}'"));
    }
    Ok(lines.join("\n") + "\n")
}

/// Parses a Stencil profile JSON (supports either direct profile object, `{ "stencil": { ... } }`,
/// or `{ "profile": { ... } }` envelopes returned by Release Hub).
pub fn parse_stencil_profile_json(raw: &str) -> Result<ParsedStencilProfile, String> {
    if raw.len() > 256 * 1024 {
        return Err(String::from("Stencil profile JSON exceeds 256 KiB limit"));
    }
    let val: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid Stencil profile JSON: {e}"))?;
    let target = val
        .get("profile")
        .and_then(|p| p.get("stencil").or(Some(p)))
        .or_else(|| val.get("stencil"))
        .unwrap_or(&val);
    let obj = target
        .as_object()
        .ok_or_else(|| String::from("Stencil profile JSON must be an object"))?;
    let stencil_id = obj
        .get("stencil_id")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_stencil_slug(s))
        .ok_or_else(|| String::from("Missing or invalid stencil_id in Stencil profile JSON"))?
        .to_string();
    let arr = obj
        .get("enabled_panel_ids")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| String::from("Missing enabled_panel_ids array in Stencil profile JSON"))?;
    let mut raw_ids = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| String::from("Non-string entry in enabled_panel_ids"))?;
        raw_ids.push(s);
    }
    let canon = canonicalize_panel_ids(raw_ids);
    if let Some(bad) = canon.unknown.first() {
        return Err(format!("Unknown panel id '{bad}' in Stencil profile JSON"));
    }
    if canon.resolved.is_empty() {
        return Err(String::from("Stencil profile JSON contains no active panels"));
    }
    let subscription_mode = subscription_mode_for_stencil(&stencil_id).to_string();
    let topology_profile = obj
        .get("topology_profile")
        .and_then(serde_json::Value::as_str)
        .map(String::from);
    Ok(ParsedStencilProfile {
        stencil_id,
        enabled_panel_ids: canon.resolved.into_iter().collect(),
        subscription_mode,
        topology_profile,
    })
}

/// Validates complete structural integrity of the committed SSOT menu catalog.
pub fn validate_catalog_integrity() -> Result<(), Vec<String>> {
    let cat = console_menu_catalog();
    let mut errs = Vec::new();
    if cat.schema_version != CONSOLE_MENU_CATALOG_SCHEMA {
        errs.push(format!("unexpected schema_version '{}'", cat.schema_version));
    }
    if cat.domains.len() != 8 {
        errs.push(format!("expected 8 domains, found {}", cat.domains.len()));
    }
    let mut seen_ids = BTreeSet::new();
    let mut seen_paths = BTreeSet::new();
    let domain_ids: BTreeSet<&str> = cat.domains.iter().map(|d| d.id.as_str()).collect();
    for p in &cat.panels {
        if !seen_ids.insert(p.id.as_str()) {
            errs.push(format!("duplicate panel id '{}'", p.id));
        }
        if !seen_paths.insert(p.path.as_str()) {
            errs.push(format!("duplicate panel path '{}'", p.path));
        }
        if !domain_ids.contains(p.group.as_str()) {
            errs.push(format!("panel '{}' references unknown domain '{}'", p.id, p.group));
        }
    }
    for locked in &cat.locked_panels {
        if !seen_ids.contains(locked.as_str()) {
            errs.push(format!("locked panel '{locked}' missing from panels"));
        }
    }
    for (legacy, target) in &cat.panel_aliases {
        if seen_ids.contains(legacy.as_str()) {
            errs.push(format!("alias '{legacy}' shadows active panel"));
        }
        if !seen_ids.contains(target.as_str()) {
            errs.push(format!("alias '{legacy}' targets unknown panel '{target}'"));
        }
    }
    for dep in &cat.deprecated_panels {
        if seen_ids.contains(dep.as_str()) || cat.panel_aliases.contains_key(dep) {
            errs.push(format!("deprecated panel '{dep}' conflicts with active/alias entry"));
        }
    }
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs)
    }
}

/// Validation & readiness summary for a parsed Stencil profile against the SSOT catalog.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct StencilProfileValidationSummary {
    pub stencil_id: String,
    pub subscription_mode: String,
    pub enabled_count: usize,
    pub disabled_count: usize,
    pub total_catalog_panels: usize,
    pub strictly_lite: bool,
    pub watermark_free: bool,
    pub recommended_tier: String,
    pub missing_locked_panels: Vec<String>,
    pub domain_counts: BTreeMap<String, usize>,
}

/// Evaluates a parsed Stencil profile against the canonical SSOT menu catalog.
#[must_use]
pub fn compute_profile_validation_summary(
    profile: &ParsedStencilProfile,
) -> StencilProfileValidationSummary {
    let cat = console_menu_catalog();
    let enabled_set: BTreeSet<String> = profile.enabled_panel_ids.iter().cloned().collect();
    let strictly_lite = is_panel_set_within_lite(&enabled_set);
    let strictly_standard = !strictly_lite
        && panel_ids_for_edition(EDITION_STANDARD_ID).is_some_and(|std_ids| {
            let std_set: BTreeSet<&str> = std_ids.into_iter().collect();
            enabled_set.iter().all(|pid| std_set.contains(pid.as_str()))
        });
    let recommended_tier = if strictly_lite {
        String::from("lite")
    } else if strictly_standard {
        String::from("standard")
    } else {
        String::from("enterprise")
    };
    let missing_locked_panels: Vec<String> = cat
        .locked_panels
        .iter()
        .filter(|lp| !enabled_set.contains(*lp))
        .cloned()
        .collect();
    let mut domain_counts: BTreeMap<String, usize> = BTreeMap::new();
    for dom in &cat.domains {
        domain_counts.insert(dom.id.clone(), 0);
    }
    for panel in &cat.panels {
        if enabled_set.contains(&panel.id) {
            if let Some(cnt) = domain_counts.get_mut(&panel.group) {
                *cnt += 1;
            }
        }
    }
    let total_catalog_panels = cat.panels.len();
    let enabled_count = enabled_set.len();
    let disabled_count = total_catalog_panels.saturating_sub(enabled_count);
    StencilProfileValidationSummary {
        stencil_id: profile.stencil_id.clone(),
        subscription_mode: profile.subscription_mode.clone(),
        enabled_count,
        disabled_count,
        total_catalog_panels,
        strictly_lite,
        watermark_free: strictly_lite,
        recommended_tier,
        missing_locked_panels,
        domain_counts,
    }
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_once(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            let decoded = (hi << 4) | lo;
            if decoded == 0 || decoded < 0x20 || decoded == 0x7f {
                return None;
            }
            out.push(decoded);
            i += 3;
        } else {
            if bytes[i] == 0 || bytes[i] < 0x20 || bytes[i] == 0x7f {
                return None;
            }
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Normalizes an HTTP/SPA request path for fail-closed Stencil gating.
///
/// Defeats common bypass vectors:
/// - Single and multi-layer percent encoding (`/%67overnance`, `/governance%252frules`),
/// - Mixed case (`/GOVERNANCE/Rules`, `/API/V4/Governance`),
/// - Backslashes (`\`), repeated slashes (`//`), trailing slashes (`/labs/`),
/// - Dot-segment traversal (`/overview/../governance/rules`, `/./labs`),
/// - Query strings (`?...`) and fragments (`#...`),
/// - Control characters or NUL bytes (`%00`) -> returns `None` (caller MUST fail closed).
#[must_use]
pub fn normalize_stencil_request_path(raw: &str) -> Option<String> {
    if raw.len() > 4096 {
        return None;
    }
    let trimmed = raw.trim();
    let without_frag = trimmed.split('#').next().unwrap_or(trimmed);
    let without_query = without_frag.split('?').next().unwrap_or(without_frag);
    let mut current = String::from(without_query);
    for _ in 0..3 {
        let decoded = percent_decode_once(&current)?;
        if decoded == current {
            break;
        }
        current = decoded;
    }
    // Reject residual percent-encoded slashes/dots after 3 decode rounds (deep obfuscation)
    if current.contains('%') {
        let lower_check = current.to_ascii_lowercase();
        if lower_check.contains("%2f") || lower_check.contains("%5c") || lower_check.contains("%2e") || lower_check.contains("%00") {
            return None;
        }
    }
    // Re-strip query/fragment if percent-encoded `?` or `#` was decoded into the path
    let stripped = current.split('#').next().unwrap_or(&current);
    let stripped = stripped.split('?').next().unwrap_or(stripped);
    let unified = stripped.replace('\\', "/").to_ascii_lowercase();
    let mut stack: Vec<&str> = Vec::new();
    for seg in unified.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            stack.pop();
            continue;
        }
        stack.push(seg);
    }
    if stack.is_empty() {
        Some(String::from("/"))
    } else {
        Some(format!("/{}", stack.join("/")))
    }
}

/// Parses and compares two strict SemVer strings (`major.minor.patch[-prerelease]`).
/// Stable versions sort higher than pre-releases of the same `major.minor.patch`.
#[must_use]
pub fn compare_semver_strict(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    fn parse_parts(s: &str) -> Option<((u64, u64, u64), Option<Vec<&str>>)> {
        if s.is_empty() || s.len() > 64 {
            return None;
        }
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => {
                if p.is_empty() {
                    return None;
                }
                let idents: Vec<&str> = p.split('.').collect();
                if idents.iter().any(|id| {
                    id.is_empty()
                        || !id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }) {
                    return None;
                }
                (c, Some(idents))
            }
            None => (s, None),
        };
        let mut nums = core.split('.');
        let parse_num = |seg: Option<&str>| -> Option<u64> {
            let t = seg?;
            if t.is_empty()
                || (t.len() > 1 && t.starts_with('0'))
                || !t.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            t.parse::<u64>().ok()
        };
        let major = parse_num(nums.next())?;
        let minor = parse_num(nums.next())?;
        let patch = parse_num(nums.next())?;
        if nums.next().is_some() {
            return None;
        }
        Some(((major, minor, patch), pre))
    }

    let (ca, pa) = parse_parts(a)?;
    let (cb, pb) = parse_parts(b)?;
    let core_ord = ca.cmp(&cb);
    if core_ord != std::cmp::Ordering::Equal {
        return Some(core_ord);
    }
    Some(match (pa, pb) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(ia), Some(ib)) => {
            for (xa, xb) in ia.iter().zip(ib.iter()) {
                let na = xa.parse::<u64>().ok();
                let nb = xb.parse::<u64>().ok();
                let ord = match (na, nb) {
                    (Some(va), Some(vb)) => va.cmp(&vb),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => xa.cmp(xb),
                };
                if ord != std::cmp::Ordering::Equal {
                    return Some(ord);
                }
            }
            ia.len().cmp(&ib.len())
        }
    })
}

fn tier_rank(tier: &str) -> u8 {
    match tier {
        "lite" => 0,
        "standard" => 1,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_consistent_and_editions_are_strictly_nested() {
        let cat = console_menu_catalog();
        assert_eq!(cat.schema_version, CONSOLE_MENU_CATALOG_SCHEMA);
        assert_eq!(cat.domains.len(), 8);
        assert_eq!(cat.panels.len(), 66);

        let lite = panel_ids_for_edition(EDITION_LITE_ID).unwrap();
        let std = panel_ids_for_edition(EDITION_STANDARD_ID).unwrap();
        let full = panel_ids_for_edition(EDITION_ENTERPRISE_ID).unwrap();

        let lite_set: BTreeSet<String> = lite.iter().map(|s| String::from(*s)).collect();
        let std_set: BTreeSet<String> = std.iter().map(|s| String::from(*s)).collect();
        let full_set: BTreeSet<String> = full.iter().map(|s| String::from(*s)).collect();

        assert!(lite_set.is_subset(&std_set));
        assert!(std_set.is_subset(&full_set));
        assert_eq!(full_set.len(), 66);

        // Locked panels must always be in Lite
        for locked in &cat.locked_panels {
            assert!(lite_set.contains(locked), "locked panel '{locked}' must be in Lite");
        }
        // Change management panels must be in Standard and not Lite
        for chg in ["change-requests", "change-calendar", "change-policies"] {
            assert!(!lite_set.contains(chg), "'{chg}' must stay above Lite");
            assert!(std_set.contains(chg), "'{chg}' must be in Standard");
        }
        // Spoofing check: adding a single non-Lite panel breaks subset check
        let mut spoof = lite_set.clone();
        spoof.insert(String::from("hil-queue"));
        assert!(is_panel_set_within_lite(&lite_set));
        assert!(!is_panel_set_within_lite(&spoof));

        // Verify all role templates contain valid panel IDs, locked core panels, and required deps
        assert_eq!(cat.edition_templates.len(), 4);
        for tpl in &cat.edition_templates {
            let tpl_set: BTreeSet<String> = tpl.panels.iter().cloned().collect();
            for pid in &tpl.panels {
                assert!(
                    full_set.contains(pid),
                    "template '{}' references unknown panel '{pid}'",
                    tpl.id
                );
            }
            for locked in &cat.locked_panels {
                assert!(
                    tpl_set.contains(locked),
                    "template '{}' missing locked panel '{locked}'",
                    tpl.id
                );
            }
            assert_eq!(
                resolve_required_panels(&tpl_set),
                tpl_set,
                "template '{}' must satisfy transitive requires_panels dependencies",
                tpl.id
            );
            assert!(
                !is_panel_set_within_lite(&tpl_set),
                "specialized role template '{}' includes non-lite capabilities",
                tpl.id
            );
        }

        // Verify dependency resolution pulls in change-policies for change-requests
        let mut req_only = BTreeSet::new();
        req_only.insert(String::from("change-requests"));
        let resolved = resolve_required_panels(&req_only);
        assert!(resolved.contains("change-policies"));
        assert!(resolved.contains("dashboard"));
        assert!(resolved.contains("audit"));
        assert!(resolved.contains("settings-general"));

        // Verify alias & deprecation table invariants on the committed catalog
        for (legacy_id, target_id) in &cat.panel_aliases {
            assert!(
                !full_set.contains(legacy_id),
                "panel alias key '{legacy_id}' must not shadow an active panel ID"
            );
            assert!(
                full_set.contains(target_id),
                "panel alias '{legacy_id}' -> '{target_id}' must target a valid active panel ID"
            );
        }
        for dep in &cat.deprecated_panels {
            assert!(
                !full_set.contains(dep),
                "deprecated panel '{dep}' must not be an active panel ID"
            );
            assert!(
                !cat.panel_aliases.contains_key(dep),
                "deprecated panel '{dep}' must not also be an alias key"
            );
        }
    }

    #[test]
    fn canonicalize_panel_ids_migrates_aliases_drops_deprecated_and_flags_unknown() {
        let valid: BTreeSet<&str> = ["dashboard", "code-security", "audit"].into_iter().collect();
        let mut aliases = BTreeMap::new();
        aliases.insert(String::from("legacy-sec"), String::from("code-security"));
        let deprecated: BTreeSet<&str> = ["old-removed-view"].into_iter().collect();

        let res = canonicalize_panel_ids_with_tables(
            ["dashboard", "legacy-sec", "old-removed-view", "totally-fake"],
            &valid,
            &aliases,
            &deprecated,
        );
        assert_eq!(
            res.resolved,
            [String::from("dashboard"), String::from("code-security")]
                .into_iter()
                .collect()
        );
        assert_eq!(
            res.migrated_aliases,
            vec![(String::from("legacy-sec"), String::from("code-security"))]
        );
        assert_eq!(res.dropped_deprecated, vec![String::from("old-removed-view")]);
        assert_eq!(res.unknown, vec![String::from("totally-fake")]);

        assert_eq!(
            subscription_mode_for_stencil(EDITION_LITE_ID),
            SUBSCRIPTION_MODE_EDITION_TRACK
        );
        assert_eq!(
            subscription_mode_for_stencil(ROLE_SECURITY_WATCH_ID),
            SUBSCRIPTION_MODE_EDITION_TRACK
        );
        assert_eq!(
            subscription_mode_for_stencil("custom-my-ops"),
            SUBSCRIPTION_MODE_PINNED_CUSTOM
        );
    }

    #[test]
    fn shared_contract_helpers_validate_diff_export_and_parse_profiles() {
        assert!(validate_catalog_integrity().is_ok());

        let lite: BTreeSet<String> = lite_panel_id_set();
        let std: BTreeSet<String> = panel_ids_for_edition(EDITION_STANDARD_ID)
            .unwrap()
            .into_iter()
            .map(String::from)
            .collect();
        let d = diff_panel_sets(&lite, &std);
        assert_eq!(d.common_count, lite.len());
        assert!(d.removed.is_empty());
        assert!(d.added.contains(&String::from("hil-queue")));

        let env_txt = render_stencil_env_exports("lite-observe-alert", &lite).expect("env export");
        assert!(env_txt.contains("FDAI_STENCIL_ID='lite-observe-alert'"));
        assert!(env_txt.contains("FDAI_STENCIL_EDITION='lite-observe-alert'"));
        assert!(env_txt.contains("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS='1'"));
        assert!(render_stencil_env_exports("bad;rm -rf /", &lite).is_err());

        let envelope = r#"{"profile":{"stencil":{"stencil_id":"custom-ops","topology_profile":"standard-sre","enabled_panel_ids":["dashboard","audit","settings-general","incidents"]}}}"#;
        let parsed = parse_stencil_profile_json(envelope).expect("parse envelope");
        assert_eq!(parsed.stencil_id, "custom-ops");
        assert_eq!(parsed.subscription_mode, SUBSCRIPTION_MODE_PINNED_CUSTOM);
        assert_eq!(parsed.enabled_panel_ids.len(), 4);
        assert!(parse_stencil_profile_json(r#"{"stencil_id":"bad id","enabled_panel_ids":["dashboard"]}"#).is_err());

        let summary = compute_profile_validation_summary(&parsed);
        assert!(summary.strictly_lite);
        assert!(summary.watermark_free);
        assert_eq!(summary.recommended_tier, "lite");
        assert!(summary.missing_locked_panels.is_empty());
        assert_eq!(summary.enabled_count, 4);
    }

    #[test]
    fn normalize_stencil_request_path_defeats_encoding_case_slash_and_traversal_bypasses() {
        assert_eq!(
            normalize_stencil_request_path("/GOVERNANCE/Rules/"),
            Some(String::from("/governance/rules"))
        );
        assert_eq!(
            normalize_stencil_request_path("/%67overnance/%72ules?tab=1#sec"),
            Some(String::from("/governance/rules"))
        );
        assert_eq!(
            normalize_stencil_request_path("/governance%252frules"),
            Some(String::from("/governance/rules"))
        );
        assert_eq!(
            normalize_stencil_request_path("//overview/../governance///rules/"),
            Some(String::from("/governance/rules"))
        );
        assert_eq!(
            normalize_stencil_request_path("/overview/..\\labs\\demo/"),
            Some(String::from("/labs/demo"))
        );
        assert_eq!(
            normalize_stencil_request_path("/"),
            Some(String::from("/"))
        );
        // NUL and malformed percent sequences must fail closed
        assert_eq!(normalize_stencil_request_path("/governance%00/rules"), None);
        assert_eq!(normalize_stencil_request_path("/governance%ZZ"), None);
    }

    #[test]
    fn compare_semver_strict_orders_stable_and_prereleases_correctly() {
        use std::cmp::Ordering;
        assert_eq!(compare_semver_strict("1.0.0", "1.0.0"), Some(Ordering::Equal));
        assert_eq!(compare_semver_strict("1.0.0", "1.0.0-rc.1"), Some(Ordering::Greater));
        assert_eq!(compare_semver_strict("1.0.0-alpha.2", "1.0.0-alpha.10"), Some(Ordering::Less));
        assert_eq!(compare_semver_strict("1.2.0", "1.10.0"), Some(Ordering::Less));
        assert_eq!(compare_semver_strict("2.0.0", "1.99.99"), Some(Ordering::Greater));
        assert_eq!(compare_semver_strict("01.0.0", "1.0.0"), None);
        assert_eq!(compare_semver_strict("not-semver", "1.0.0"), None);
    }
}
