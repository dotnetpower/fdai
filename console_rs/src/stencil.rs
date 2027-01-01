// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Build-time and runtime Stencil menu enforcement for FDAI Console v1 (`fdai-console-v1`).
//!
//! Honors `FDAI_STENCIL_ENABLED_PANELS`, `FDAI_STENCIL_DISABLED_PANELS`, `FDAI_STENCIL_ID`,
//! and `FDAI_STENCIL_ENFORCE_INACTIVE_MENUS` from both compile-time (`option_env!`, tracked via
//! `build.rs`) and runtime (`std::env::var`), with fail-closed intersection semantics:
//! panels excluded at build time can never be re-enabled at runtime.

use crate::domains;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const LOCKED_CORE_PANELS: [&str; 3] = ["audit", "dashboard", "settings-general"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StencilPolicy {
    pub stencil_id: Option<String>,
    pub active: bool,
    pub enforcement_mode: &'static str,
    pub source: &'static str,
    pub enabled_panels: BTreeSet<String>,
    pub disabled_panels: BTreeSet<String>,
}

fn parse_csv_tokens(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn validate_panel_list(
    raw: &str,
    var_name: &str,
    valid: &BTreeSet<&str>,
) -> Result<BTreeSet<String>, String> {
    let tokens = parse_csv_tokens(raw);
    if tokens.is_empty() {
        return Err(format!("{var_name} contains no valid panel identifiers"));
    }
    let canon = fdai_contracts::console_menu_catalog::canonicalize_panel_ids(
        tokens.iter().map(String::as_str),
    );
    if let Some(unknown) = canon.unknown.first() {
        return Err(format!("Unknown panel identifier '{unknown}' in {var_name}"));
    }
    let mut set = BTreeSet::new();
    for tok in canon.resolved {
        if !valid.contains(tok.as_str()) {
            return Err(format!("Unknown panel identifier '{tok}' in {var_name}"));
        }
        set.insert(tok);
    }
    Ok(set)
}

fn resolve_edition_panels(
    raw_edition: &str,
    var_name: &str,
    valid: &BTreeSet<&str>,
) -> Result<(String, BTreeSet<String>), String> {
    let trimmed = raw_edition.trim();
    let canonical = fdai_contracts::console_menu_catalog::normalize_edition_id(trimmed)
        .ok_or_else(|| format!("Unknown edition identifier '{trimmed}' in {var_name}"))?;
    let ids = fdai_contracts::console_menu_catalog::panel_ids_for_edition(canonical)
        .ok_or_else(|| format!("No panel catalog defined for edition '{canonical}' in {var_name}"))?;
    let set: BTreeSet<String> = ids
        .into_iter()
        .filter(|id| valid.contains(id))
        .map(String::from)
        .collect();
    if set.is_empty() {
        return Err(format!("Edition '{canonical}' in {var_name} resolves to zero valid panels"));
    }
    Ok((String::from(canonical), set))
}

fn read_stencil_profile_file(raw_path: &str) -> Result<String, String> {
    const MAX_STENCIL_PROFILE_BYTES: u64 = 256 * 1024;
    let p = std::path::Path::new(raw_path.trim());
    let meta = std::fs::symlink_metadata(p)
        .map_err(|e| format!("Failed to stat FDAI_STENCIL_PROFILE_FILE '{}': {e}", p.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!(
            "FDAI_STENCIL_PROFILE_FILE '{}' must be a regular non-symlink file",
            p.display()
        ));
    }
    if meta.len() == 0 || meta.len() > MAX_STENCIL_PROFILE_BYTES {
        return Err(format!(
            "FDAI_STENCIL_PROFILE_FILE '{}' size {} out of allowed bounds",
            p.display(),
            meta.len()
        ));
    }
    std::fs::read_to_string(p)
        .map_err(|e| format!("Failed to read FDAI_STENCIL_PROFILE_FILE '{}': {e}", p.display()))
}

fn validate_enforce_token(raw: Option<&str>, active: bool) -> Result<(), String> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    match val.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(()),
        "0" | "false" | "no" | "off" => {
            if active {
                Err(String::from(
                    "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS cannot disable fail-closed enforcement while a Stencil is active",
                ))
            } else {
                Ok(())
            }
        }
        _ => Err(format!(
            "Invalid FDAI_STENCIL_ENFORCE_INACTIVE_MENUS boolean token: '{val}'"
        )),
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StencilLayerInput<'a> {
    pub enabled: Option<&'a str>,
    pub disabled: Option<&'a str>,
    pub stencil_id: Option<&'a str>,
    pub enforce: Option<&'a str>,
    pub edition: Option<&'a str>,
    pub profile_json: Option<&'a str>,
}

/// Returns the alert id of an alert deep link (`?alert=<id>`), accepting only the characters the
/// alert dispatcher emits.
pub(crate) fn alert_link_id(query: Option<&str>) -> Option<&str> {
    query?
        .split('&')
        .find_map(|pair| pair.strip_prefix("alert="))
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 64
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

impl StencilPolicy {
    /// Returns an unscoped policy with all 65 Console v1 panels enabled.
    #[must_use]
    pub fn unscoped() -> Self {
        let enabled_panels: BTreeSet<String> = domains::all_panel_ids()
            .into_iter()
            .map(String::from)
            .collect();
        Self {
            stencil_id: None,
            active: false,
            enforcement_mode: "unscoped",
            source: "unscoped",
            enabled_panels,
            disabled_panels: BTreeSet::new(),
        }
    }

    /// Builds a `StencilPolicy` from explicit compile-time and runtime layers (fail-closed).
    pub fn from_layers(
        compile: StencilLayerInput<'_>,
        runtime: StencilLayerInput<'_>,
    ) -> Result<Self, String> {
        let all_ids = domains::all_panel_ids();
        let valid: BTreeSet<&str> = all_ids.iter().copied().collect();
        let mut enabled: BTreeSet<String> = all_ids.iter().map(|s| String::from(*s)).collect();
        let mut compile_active = false;
        let mut runtime_active = false;
        let mut derived_id: Option<String> = None;

        if let Some(raw_ed) = compile.edition.map(str::trim).filter(|s| !s.is_empty()) {
            compile_active = true;
            let (canon_ed, chosen) =
                resolve_edition_panels(raw_ed, "FDAI_STENCIL_EDITION (compile)", &valid)?;
            enabled = enabled.intersection(&chosen).cloned().collect();
            derived_id = Some(canon_ed);
        }
        if let Some(raw) = compile.enabled.map(str::trim).filter(|s| !s.is_empty()) {
            compile_active = true;
            let chosen = validate_panel_list(raw, "FDAI_STENCIL_ENABLED_PANELS (compile)", &valid)?;
            enabled = enabled.intersection(&chosen).cloned().collect();
        } else if let Some(ed_id) = compile.stencil_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(ed_panels) =
                fdai_contracts::console_menu_catalog::panel_ids_for_edition(ed_id)
            {
                compile_active = true;
                let chosen: BTreeSet<String> = ed_panels.into_iter().map(String::from).collect();
                enabled = enabled.intersection(&chosen).cloned().collect();
            }
        }
        if let Some(raw) = compile.disabled.map(str::trim).filter(|s| !s.is_empty()) {
            compile_active = true;
            let blocked =
                validate_panel_list(raw, "FDAI_STENCIL_DISABLED_PANELS (compile)", &valid)?;
            for locked in LOCKED_CORE_PANELS {
                if blocked.contains(locked) {
                    return Err(format!(
                        "Locked core panel '{locked}' cannot be disabled in FDAI_STENCIL_DISABLED_PANELS (compile)"
                    ));
                }
            }
            for item in blocked {
                enabled.remove(&item);
            }
        }

        if let Some(raw_prof) = runtime.profile_json.map(str::trim).filter(|s| !s.is_empty()) {
            runtime_active = true;
            let parsed =
                fdai_contracts::console_menu_catalog::parse_stencil_profile_json(raw_prof)?;
            let chosen: BTreeSet<String> = parsed
                .enabled_panel_ids
                .into_iter()
                .filter(|id| valid.contains(id.as_str()))
                .collect();
            enabled = enabled.intersection(&chosen).cloned().collect();
            derived_id = Some(parsed.stencil_id);
        }
        if let Some(raw_ed) = runtime.edition.map(str::trim).filter(|s| !s.is_empty()) {
            runtime_active = true;
            let (canon_ed, chosen) =
                resolve_edition_panels(raw_ed, "FDAI_STENCIL_EDITION", &valid)?;
            enabled = enabled.intersection(&chosen).cloned().collect();
            if derived_id.is_none() {
                derived_id = Some(canon_ed);
            }
        }
        if let Some(raw) = runtime.enabled.map(str::trim).filter(|s| !s.is_empty()) {
            runtime_active = true;
            let chosen = validate_panel_list(raw, "FDAI_STENCIL_ENABLED_PANELS", &valid)?;
            // Intersection preserves build-time exclusion: runtime cannot re-enable compiled-out panels.
            enabled = enabled.intersection(&chosen).cloned().collect();
        } else if let Some(ed_id) = runtime.stencil_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(ed_panels) =
                fdai_contracts::console_menu_catalog::panel_ids_for_edition(ed_id)
            {
                runtime_active = true;
                let chosen: BTreeSet<String> = ed_panels.into_iter().map(String::from).collect();
                enabled = enabled.intersection(&chosen).cloned().collect();
            }
        }
        if let Some(raw) = runtime.disabled.map(str::trim).filter(|s| !s.is_empty()) {
            runtime_active = true;
            let blocked = validate_panel_list(raw, "FDAI_STENCIL_DISABLED_PANELS", &valid)?;
            for locked in LOCKED_CORE_PANELS {
                if blocked.contains(locked) {
                    return Err(format!(
                        "Locked core panel '{locked}' cannot be disabled in FDAI_STENCIL_DISABLED_PANELS"
                    ));
                }
            }
            for item in blocked {
                enabled.remove(&item);
            }
        }

        let active = compile_active || runtime_active;
        validate_enforce_token(compile.enforce, active)?;
        validate_enforce_token(runtime.enforce, active)?;

        if active {
            for locked in LOCKED_CORE_PANELS {
                if !enabled.contains(locked) {
                    return Err(format!(
                        "Locked core panel '{locked}' must remain enabled in active Stencil policy"
                    ));
                }
            }
        }

        let disabled: BTreeSet<String> = all_ids
            .iter()
            .filter(|id| !enabled.contains(**id))
            .map(|id| String::from(*id))
            .collect();

        let stencil_id = runtime
            .stencil_id
            .or(compile.stencil_id)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or(derived_id);

        let source = match (compile_active, runtime_active) {
            (true, true) => "compile-and-runtime",
            (true, false) => "compile-time",
            (false, true) => "runtime-env",
            (false, false) => "unscoped",
        };

        Ok(Self {
            stencil_id,
            active,
            enforcement_mode: if active { "fail-closed" } else { "unscoped" },
            source,
            enabled_panels: enabled,
            disabled_panels: disabled,
        })
    }

    /// Loads compile-time (`option_env!`) + runtime (`std::env::var` / `FDAI_STENCIL_PROFILE_FILE`)
    /// Stencil configuration.
    pub fn from_current_env_checked() -> Result<Self, String> {
        let rt_enabled = std::env::var("FDAI_STENCIL_ENABLED_PANELS")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let rt_disabled = std::env::var("FDAI_STENCIL_DISABLED_PANELS")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let rt_id = std::env::var("FDAI_STENCIL_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("FDAI_EDITION")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| {
                std::env::var("FDAI_STENCIL_EDITION")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            });
        let rt_enforce = std::env::var("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS").ok();
        let rt_edition = std::env::var("FDAI_STENCIL_EDITION").ok();
        let rt_profile_json = match std::env::var("FDAI_STENCIL_PROFILE_FILE") {
            Ok(path) if !path.trim().is_empty() => Some(read_stencil_profile_file(&path)?),
            _ => None,
        };
        let compile_id = option_env!("FDAI_STENCIL_ID")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| option_env!("FDAI_EDITION").filter(|s| !s.trim().is_empty()))
            .or_else(|| option_env!("FDAI_STENCIL_EDITION").filter(|s| !s.trim().is_empty()));
        Self::from_layers(
            StencilLayerInput {
                enabled: option_env!("FDAI_STENCIL_ENABLED_PANELS"),
                disabled: option_env!("FDAI_STENCIL_DISABLED_PANELS"),
                stencil_id: compile_id,
                enforce: option_env!("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"),
                edition: option_env!("FDAI_STENCIL_EDITION"),
                profile_json: None,
            },
            StencilLayerInput {
                enabled: rt_enabled.as_deref(),
                disabled: rt_disabled.as_deref(),
                stencil_id: rt_id.as_deref(),
                enforce: rt_enforce.as_deref(),
                edition: rt_edition.as_deref(),
                profile_json: rt_profile_json.as_deref(),
            },
        )
    }

    /// Loads Stencil configuration for library callers; fails closed to locked core panels on malformed runtime env.
    #[must_use]
    pub fn from_current_env_fail_closed() -> Self {
        Self::from_current_env_checked().unwrap_or_else(|_| {
            let locked: BTreeSet<String> = LOCKED_CORE_PANELS
                .iter()
                .map(|s| String::from(*s))
                .collect();
            let disabled: BTreeSet<String> = domains::all_panel_ids()
                .into_iter()
                .filter(|id| !locked.contains(*id))
                .map(String::from)
                .collect();
            Self {
                stencil_id: Some(String::from("fail-closed-invalid-config")),
                active: true,
                enforcement_mode: "fail-closed",
                source: "fail-closed-fallback",
                enabled_panels: locked,
                disabled_panels: disabled,
            }
        })
    }

    #[must_use]
    pub fn is_panel_enabled(&self, panel_id: &str) -> bool {
        !self.active || self.enabled_panels.contains(panel_id)
    }

    /// Returns `true` iff this Console instance actively enforces a fail-closed strictly-Lite
    /// (`lite-observe-alert` or a strict subset of its canonical panel allowlist)
    /// policy, excluding fail-closed invalid-config fallbacks.
    #[must_use]
    pub fn is_watermark_free_lite(&self) -> bool {
        self.active
            && self.enforcement_mode == "fail-closed"
            && self.source != "fail-closed-fallback"
            && fdai_contracts::console_menu_catalog::is_panel_set_within_lite(&self.enabled_panels)
    }

    #[must_use]
    pub fn enabled_panels_for_domain(&self, domain_id: &str) -> Vec<&'static str> {
        domain_panels(domain_id)
            .iter()
            .copied()
            .filter(|pid| self.is_panel_enabled(pid))
            .collect()
    }

    #[must_use]
    pub fn is_domain_enabled(&self, domain_id: &str) -> bool {
        !self.active || !self.enabled_panels_for_domain(domain_id).is_empty()
    }

    #[must_use]
    pub fn first_enabled_panel_for_domain(&self, domain_id: &str) -> Option<&'static str> {
        self.enabled_panels_for_domain(domain_id).into_iter().next()
    }

    /// Where an alert link lands when this edition excludes the panel it names. Alert senders do not
    /// know the installed edition, so the Console resolves the closest screen it serves.
    #[must_use]
    pub fn alert_fallback_panel(&self) -> &'static str {
        ["incidents", "alert-quality"]
            .into_iter()
            .find(|id| self.is_panel_enabled(id))
            .unwrap_or("dashboard")
    }

    /// Where a link from a message (`?alert=<id>`) goes, or `None` when the page itself may open.
    ///
    /// A message links to the screen of its topic, but only the alert screen opens one alert. The
    /// change calendar stays: people go there to reduce the messages about changes.
    #[must_use]
    pub fn alert_link_screen(&self, page: &str, query: Option<&str>) -> Option<String> {
        let alert = alert_link_id(query)?;
        let Some(RouteStencilTarget::PanelPage { panel_id }) = resolve_route_target(page) else {
            return None;
        };
        let panel_id = panel_id.as_str();
        let path = crate::shell::canonical_panel_path;
        let opens = self.is_panel_enabled(panel_id);
        if self.is_panel_enabled("alert-quality") && !(opens && panel_id == "change-calendar") {
            return Some(format!("{}?item={alert}", path("alert-quality")));
        }
        (!opens).then(|| format!("{}?alert={alert}", path(self.alert_fallback_panel())))
    }

    #[must_use]
    pub fn to_bootstrap_json(&self) -> Value {
        let enabled: Vec<&str> = self.enabled_panels.iter().map(String::as_str).collect();
        let disabled: Vec<&str> = self.disabled_panels.iter().map(String::as_str).collect();
        json!({
            "active": self.active,
            "stencilId": self.stencil_id,
            "enforcementMode": self.enforcement_mode,
            "source": self.source,
            "enabledPanels": enabled,
            "disabledPanels": disabled,
            "enabledCount": self.enabled_panels.len(),
            "totalPanels": self.enabled_panels.len() + self.disabled_panels.len(),
        })
    }

    #[must_use]
    pub fn filtered_domain_manifest(&self) -> Vec<Value> {
        [
            ("overview", "/overview"),
            ("operations", "/operations"),
            ("agents", "/agents"),
            ("governance", "/governance"),
            ("evidence", "/evidence"),
            ("settings", "/settings"),
            ("labs", "/labs"),
            ("chat", "/chat"),
        ]
        .into_iter()
        .filter_map(|(id, route)| {
            let panels = self.enabled_panels_for_domain(id);
            if self.active && panels.is_empty() {
                None
            } else {
                Some(json!({ "id": id, "route": route, "panels": panels }))
            }
        })
        .collect()
    }
}

#[must_use]
pub fn domain_panels(domain_id: &str) -> &'static [&'static str] {
    match domain_id {
        "overview" => domains::overview::panel_ids(),
        "operations" => domains::operations::panel_ids(),
        "agents" => domains::agents::panel_ids(),
        "governance" => domains::governance::panel_ids(),
        "evidence" => domains::evidence::panel_ids(),
        "settings" => domains::settings::panel_ids(),
        "labs" => domains::labs::panel_ids(),
        "chat" => domains::chat::panel_ids(),
        _ => &[],
    }
}

#[must_use]
pub fn default_panel_for_domain(domain_id: &str) -> Option<&'static str> {
    match domain_id {
        "overview" => Some("dashboard"),
        "operations" => Some("live"),
        "agents" => Some("agents"),
        "governance" => Some("rules"),
        "evidence" => Some("audit"),
        "settings" => Some("settings-general"),
        "labs" => Some("labs"),
        "chat" => Some("command-deck-chat"),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RouteStencilTarget {
    /// Domain root page (e.g. `/operations`, `/labs`).
    DomainRoot {
        domain: &'static str,
        default_panel: &'static str,
    },
    /// Specific Console panel page (canonical or legacy flat alias).
    PanelPage { panel_id: String },
    /// Domain/panel JSON API endpoint under `/api/v1/...`.
    ApiEndpoint {
        domain: &'static str,
        panel_id: Option<&'static str>,
    },
    /// JSON API that several panels read; any one of them keeps it reachable.
    SharedApi {
        panel_ids: &'static [&'static str],
    },
}

/// Maps an HTTP request path to its governing Stencil target, if any.
#[must_use]
pub fn resolve_route_target(raw_path: &str) -> Option<RouteStencilTarget> {
    let clean = raw_path.trim_end_matches('/');
    let path = if clean.is_empty() { "/" } else { clean };

    match path {
        "/" | "/overview" => {
            return Some(RouteStencilTarget::DomainRoot {
                domain: "overview",
                default_panel: "dashboard",
            });
        }
        "/operations" => {
            return Some(RouteStencilTarget::DomainRoot {
                domain: "operations",
                default_panel: "live",
            });
        }
        "/agents" => {
            return Some(RouteStencilTarget::DomainRoot {
                domain: "agents",
                default_panel: "agents",
            });
        }
        "/governance" => {
            return Some(RouteStencilTarget::DomainRoot {
                domain: "governance",
                default_panel: "rules",
            });
        }
        "/evidence" => {
            return Some(RouteStencilTarget::DomainRoot {
                domain: "evidence",
                default_panel: "audit",
            });
        }
        "/settings" => {
            return Some(RouteStencilTarget::DomainRoot {
                domain: "settings",
                default_panel: "settings-general",
            });
        }
        "/labs" => {
            return Some(RouteStencilTarget::DomainRoot {
                domain: "labs",
                default_panel: "labs",
            });
        }
        "/components" | "/components-v2" => {
            return Some(RouteStencilTarget::PanelPage {
                panel_id: String::from("components-overview"),
            });
        }
        "/chat" => {
            return Some(RouteStencilTarget::PanelPage {
                panel_id: String::from("command-deck-chat"),
            });
        }
        _ => {}
    }

    if let Some(rest) = path
        .strip_prefix("/api/v1/")
        .or_else(|| path.strip_prefix("/api/v4/"))
    {
        return resolve_api_target(rest);
    }

    if path.starts_with("/chat/sessions/") {
        return Some(RouteStencilTarget::PanelPage {
            panel_id: String::from("command-deck-chat"),
        });
    }

    if path == "/agents/deliberations" || path.starts_with("/agents/deliberations/") {
        return Some(RouteStencilTarget::PanelPage {
            panel_id: String::from("agent-activity"),
        });
    }

    if path == "/changes" || path == "/changes/requests" {
        return Some(RouteStencilTarget::PanelPage {
            panel_id: String::from("change-requests"),
        });
    }
    if path == "/changes/calendar" {
        return Some(RouteStencilTarget::PanelPage {
            panel_id: String::from("change-calendar"),
        });
    }
    if path == "/changes/policies" {
        return Some(RouteStencilTarget::PanelPage {
            panel_id: String::from("change-policies"),
        });
    }

    if path.starts_with("/overview/resources/resource/")
        || path.starts_with("/overview/dashboard-v2/resource/")
        || path.starts_with("/resource/")
    {
        return Some(RouteStencilTarget::PanelPage {
            panel_id: String::from("resources"),
        });
    }

    if let Some(suffix) = path.strip_prefix("/settings/") {
        let candidate = format!("settings-{suffix}");
        if domains::settings::panel_ids().contains(&candidate.as_str()) {
            return Some(RouteStencilTarget::PanelPage {
                panel_id: candidate,
            });
        }
        return None;
    }

    if let Some(sub) = path.strip_prefix("/labs/") {
        if domains::labs::panel_ids().contains(&sub) {
            return Some(RouteStencilTarget::PanelPage {
                panel_id: sub.to_string(),
            });
        }
        return None;
    }

    for (prefix, ids) in [
        ("/overview/", domains::overview::panel_ids()),
        ("/operations/", domains::operations::panel_ids()),
        ("/agents/", domains::agents::panel_ids()),
        ("/governance/", domains::governance::panel_ids()),
        ("/evidence/", domains::evidence::panel_ids()),
    ] {
        if let Some(sub) = path.strip_prefix(prefix) {
            if ids.contains(&sub) {
                return Some(RouteStencilTarget::PanelPage {
                    panel_id: sub.to_string(),
                });
            }
            return None;
        }
    }

    // Legacy flat panel alias (e.g. `/gpu`, `/hil-queue`, `/settings-models`)
    if let Some(flat) = path.strip_prefix('/') {
        if !flat.contains('/') && domains::all_panel_ids().contains(&flat) {
            return Some(RouteStencilTarget::PanelPage {
                panel_id: flat.to_string(),
            });
        }
    }

    None
}

fn resolve_api_target(rest: &str) -> Option<RouteStencilTarget> {
    // Every screen shows who holds which right (`window.FdaiRights`), so this list belongs to no panel.
    if rest.trim_matches('/') == "governance/ontology/relations/rights" {
        return None;
    }
    // The vulnerability tab of the rules screen checks an image or a repository again with these two.
    if matches!(rest.trim_matches('/'), "operations/code-security/scans" | "operations/code-security/scan-image") {
        return Some(RouteStencilTarget::SharedApi { panel_ids: &["code-security", "rules"] });
    }
    let mut parts = rest.split('/').filter(|s| !s.is_empty());
    let domain = parts.next()?;
    let seg = parts.next().unwrap_or("");
    match (domain, seg) {
        ("operations", "security") => {
            return Some(RouteStencilTarget::SharedApi {
                panel_ids: &["code-security", "vulnerability-risk"],
            });
        }
        // The chat scope picker lists the same observed scopes as the Managed scope panel.
        ("governance", "scope") => {
            return Some(RouteStencilTarget::SharedApi {
                panel_ids: &["scope", "command-deck-chat"],
            });
        }
        _ => {}
    }
    match domain {
        "overview" => {
            let panel = match seg {
                "dashboard" => Some("dashboard"),
                "resources" => Some("resources"),
                "outcomes" => Some("operating-outcomes"),
                "control-assurance" => Some("control-assurance"),
                "verticals" => Some("verticals"),
                "cost-governance" => Some("cost-governance"),
                "llm-cost" => Some("llm-cost"),
                _ => None,
            };
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "overview",
                panel_id: panel,
            })
        }
        "operations" => {
            let panel = match seg {
                "live" => Some("live"),
                "gpu" => Some("gpu"),
                "change-history" => Some("change-history"),
                "incidents" => Some("incidents"),
                "code-security" => Some("code-security"),
                "vulnerability-risk" => Some("vulnerability-risk"),
                "baselines" | "configuration-baselines" => Some("configuration-baselines"),
                "threat-map" => Some("threat-map"),
                "hil-queue" => Some("hil-queue"),
                "alert-quality" => Some("alert-quality"),
                "detection-readiness" => Some("detection-readiness"),
                "conversation-delivery" => Some("settings-integrations"),
                "workflow-apps" | "automation" => Some("workflow-apps"),
                "automation-blueprints" => Some("automation-blueprints"),
                "processes" => Some("processes"),
                "scheduler-runs" => Some("scheduler-runs"),
                "background-tasks" => Some("background-tasks"),
                "scheduled-continuations" => Some("workflow-apps"),
                "change-requests" => Some("change-requests"),
                "change-calendar" => Some("change-calendar"),
                "provision" => Some("settings-provision"),
                "onboarding" => Some("settings-scope"),
                _ => None,
            };
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: panel,
            })
        }
        "agents" => {
            let panel = match seg {
                "roster" | "fleet" => Some("agents"),
                "pantheon" => Some("pantheon"),
                "handover" => Some("handover"),
                "activity" | "agent-activity" | "deliberations" => Some("agent-activity"),
                "skills" => Some("skills"),
                "capabilities" => Some("capabilities"),
                _ => None,
            };
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "agents",
                panel_id: panel,
            })
        }
        "governance" => {
            let panel = match seg {
                "rules" => Some("rules"),
                "trust-routing" => Some("trust-routing"),
                "ontology" => Some("ontology"),
                "architecture" => Some("architecture"),
                "blast-radius" => Some("blast-radius"),
                "promotion-gates" => Some("promotion-gates"),
                "workflows" | "workflow-builder" => Some("workflow-builder"),
                "knowledge" => Some("knowledge"),
                "repositories" => Some("repositories"),
                "documents" => Some("documents"),
                "change-policies" => Some("change-policies"),
                _ => None,
            };
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "governance",
                panel_id: panel,
            })
        }
        "evidence" => {
            let panel = match seg {
                "audit" => Some("audit"),
                "trace" => Some("trace"),
                "rca" => Some("rca"),
                "browser-evidence" => Some("browser-evidence"),
                "conversations" | "conversation-search" => Some("conversation-search"),
                "reports" => Some("reports"),
                _ => None,
            };
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "evidence",
                panel_id: panel,
            })
        }
        "labs" => {
            let panel = match seg {
                "aks-commerce" => Some("aks-commerce"),
                "assurance-twin" => Some("assurance-twin"),
                "forecast-learning" => Some("forecast-learning"),
                "conversation-assurance" => Some("conversation-assurance"),
                "context-selection-comparisons" => Some("context-selection-comparisons"),
                "agent-gateway" => Some("agent-gateway"),
                "threat-map" => Some("threat-map"),
                _ => None,
            };
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "labs",
                panel_id: panel,
            })
        }
        "settings" => {
            let panel = match seg {
                "general" => Some("settings-general"),
                "environment" => Some("settings-environment"),
                "provision" => Some("settings-provision"),
                "scope" | "azure-scope" => Some("settings-scope"),
                "models" => Some("settings-models"),
                "runtime" => Some("settings-runtime"),
                "iam" => Some("settings-iam"),
                "integrations" => Some("settings-integrations"),
                "diagnostics" => Some("settings-diagnostics"),
                "memory" => Some("settings-memory"),
                _ => None,
            };
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "settings",
                panel_id: panel,
            })
        }
        "changes" => match seg {
            "calendar" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: Some("change-calendar"),
            }),
            "policies" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "governance",
                panel_id: Some("change-policies"),
            }),
            _ => Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: Some("change-requests"),
            }),
        },
        "advisor" => match seg {
            "overview" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "overview",
                panel_id: Some("dashboard"),
            }),
            "score" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "overview",
                panel_id: Some("verticals"),
            }),
            "recommendations" | "retirements" | "assessments" => {
                Some(RouteStencilTarget::ApiEndpoint {
                    domain: "governance",
                    panel_id: Some("rules"),
                })
            }
            "workbooks" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "governance",
                panel_id: Some("ontology"),
            }),
            "alerts" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: Some("alert-quality"),
            }),
            "digests" | "export" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "evidence",
                panel_id: Some("reports"),
            }),
            "config" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "settings",
                panel_id: Some("settings-general"),
            }),
            _ => Some(RouteStencilTarget::ApiEndpoint {
                domain: "overview",
                panel_id: None,
            }),
        },
        "subscription-shield" => match seg {
            "inbox-alerts" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: Some("alert-quality"),
            }),
            "threat-intel" => Some(RouteStencilTarget::ApiEndpoint {
                domain: "governance",
                panel_id: Some("rules"),
            }),
            "catalog" | "overview" | "choke-points" | "hot-causal" => {
                Some(RouteStencilTarget::ApiEndpoint {
                    domain: "operations",
                    panel_id: Some("vulnerability-risk"),
                })
            }
            _ => Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: None,
            }),
        },
        "chat" => Some(RouteStencilTarget::ApiEndpoint {
            domain: "chat",
            panel_id: Some("command-deck-chat"),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unscoped_enables_every_panel() {
        let p = StencilPolicy::unscoped();
        assert!(!p.active);
        assert_eq!(p.enabled_panels.len(), 73);
        assert!(p.disabled_panels.is_empty());
        assert!(p.is_panel_enabled("labs"));
        assert!(p.is_panel_enabled("agent-gateway"));
        assert!(p.is_panel_enabled("components-overview"));
    }

    #[test]
    fn compile_time_exclusions_cannot_be_re_enabled_at_runtime() -> Result<(), String> {
        let p = StencilPolicy::from_layers(
            StencilLayerInput {
                enabled: Some("audit,dashboard,live,settings-general"),
                stencil_id: Some("lite-observe-alert"),
                enforce: Some("1"),
                ..StencilLayerInput::default()
            },
            StencilLayerInput {
                enabled: Some("audit,dashboard,live,hil-queue,labs,settings-general"),
                enforce: Some("1"),
                ..StencilLayerInput::default()
            },
        )?;
        assert!(p.active);
        assert_eq!(p.source, "compile-and-runtime");
        assert!(p.is_panel_enabled("dashboard"));
        assert!(p.is_panel_enabled("live"));
        assert!(!p.is_panel_enabled("hil-queue"));
        assert!(!p.is_panel_enabled("labs"));
        assert!(!p.is_domain_enabled("labs"));
        assert_eq!(p.enabled_panels.len(), 4);
        Ok(())
    }

    #[test]
    fn edition_id_resolves_canonical_panels_and_preserves_compile_intersection() -> Result<(), String> {
        let finops = StencilPolicy::from_layers(
            StencilLayerInput::default(),
            StencilLayerInput {
                stencil_id: Some("role-finops-cost"),
                enforce: Some("1"),
                ..StencilLayerInput::default()
            },
        )?;
        assert!(finops.active);
        assert_eq!(finops.enabled_panels.len(), 18);
        assert!(finops.is_panel_enabled("cost-governance"));
        assert!(!finops.is_panel_enabled("hil-queue"));
        assert!(!finops.is_panel_enabled("code-security"));

        // Compile-time Lite cannot be widened to Enterprise at runtime.
        let narrowed = StencilPolicy::from_layers(
            StencilLayerInput {
                stencil_id: Some("lite-observe-alert"),
                enforce: Some("1"),
                ..StencilLayerInput::default()
            },
            StencilLayerInput {
                stencil_id: Some("full-enterprise"),
                enforce: Some("1"),
                ..StencilLayerInput::default()
            },
        )?;
        assert!(narrowed.active);
        assert_eq!(narrowed.enabled_panels.len(), 27);
        assert!(!narrowed.is_panel_enabled("cost-governance"));
        Ok(())
    }

    #[test]
    fn rejects_unknown_panel_missing_locked_core_and_enforce_disable() {
        assert!(StencilPolicy::from_layers(
            StencilLayerInput {
                enabled: Some("audit,dashboard,settings-general,nonexistent"),
                ..StencilLayerInput::default()
            },
            StencilLayerInput::default(),
        )
        .is_err());

        assert!(StencilPolicy::from_layers(
            StencilLayerInput {
                enabled: Some("dashboard,live"),
                ..StencilLayerInput::default()
            },
            StencilLayerInput::default(),
        )
        .is_err());

        assert!(StencilPolicy::from_layers(
            StencilLayerInput {
                disabled: Some("audit"),
                ..StencilLayerInput::default()
            },
            StencilLayerInput::default(),
        )
        .is_err());

        assert!(StencilPolicy::from_layers(
            StencilLayerInput {
                enabled: Some("audit,dashboard,settings-general"),
                enforce: Some("false"),
                ..StencilLayerInput::default()
            },
            StencilLayerInput::default(),
        )
        .is_err());
    }

    #[test]
    fn route_resolution_maps_pages_and_apis() {
        for path in ["/components", "/components-v2"] {
            assert_eq!(
                resolve_route_target(path),
                Some(RouteStencilTarget::PanelPage {
                    panel_id: String::from("components-overview")
                })
            );
        }
        assert_eq!(
            resolve_route_target("/operations/hil-queue"),
            Some(RouteStencilTarget::PanelPage {
                panel_id: String::from("hil-queue")
            })
        );
        assert_eq!(
            resolve_route_target("/settings/models"),
            Some(RouteStencilTarget::PanelPage {
                panel_id: String::from("settings-models")
            })
        );
        assert_eq!(
            resolve_route_target("/labs/aks-commerce"),
            Some(RouteStencilTarget::PanelPage {
                panel_id: String::from("aks-commerce")
            })
        );
        assert_eq!(
            resolve_route_target("/api/v1/operations/hil-queue"),
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: Some("hil-queue")
            })
        );
        assert_eq!(
            resolve_route_target("/api/v1/chat/send"),
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "chat",
                panel_id: Some("command-deck-chat")
            })
        );
        assert_eq!(
            resolve_route_target(
                "/overview/resources/resource/scope-ddcc51d93c16973d/resource-group/rg-fdai-sre-lab-wus3/providers/microsoft.containerservice/managedclusters/aks-store-demo"
            ),
            Some(RouteStencilTarget::PanelPage {
                panel_id: String::from("resources")
            })
        );
        assert_eq!(
            resolve_route_target(
                "/overview/dashboard-v2/resource/scope-ddcc51d93c16973d/resource-group/rg-fdai-sre-lab-wus3/providers/microsoft.containerservice/managedclusters/aks-store-demo"
            ),
            Some(RouteStencilTarget::PanelPage {
                panel_id: String::from("resources")
            })
        );
        assert_eq!(
            resolve_route_target("/resource/scope-ddcc51d93c16973d/resource-group/rg-demo"),
            Some(RouteStencilTarget::PanelPage {
                panel_id: String::from("resources")
            })
        );
        assert_eq!(
            resolve_route_target("/api/v1/changes/requests"),
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: Some("change-requests")
            })
        );
        assert_eq!(
            resolve_route_target("/api/v1/changes/policies"),
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "governance",
                panel_id: Some("change-policies")
            })
        );
        assert_eq!(
            resolve_route_target("/api/v1/advisor/workbooks"),
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "governance",
                panel_id: Some("ontology")
            })
        );
        assert_eq!(
            resolve_route_target("/api/v1/subscription-shield/overview"),
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: Some("vulnerability-risk")
            })
        );
        assert_eq!(
            resolve_route_target("/api/v1/subscription-shield/inbox-alerts/action"),
            Some(RouteStencilTarget::ApiEndpoint {
                domain: "operations",
                panel_id: Some("alert-quality")
            })
        );
    }

    #[test]
    fn edition_profile_and_legacy_release_hub_aliases_enforce_fail_closed() {
        let lite = StencilPolicy::from_layers(
            StencilLayerInput::default(),
            StencilLayerInput {
                edition: Some("lite-observe-alert"),
                ..StencilLayerInput::default()
            },
        )
        .expect("lite edition resolves cleanly");
        assert!(lite.active);
        assert_eq!(lite.stencil_id.as_deref(), Some("lite-observe-alert"));
        assert!(lite.is_panel_enabled("dashboard"));
        assert!(lite.is_panel_enabled("rules"));
        assert!(lite.is_panel_enabled("live"));
        assert!(!lite.is_panel_enabled("code-security"));
        assert!(!lite.is_panel_enabled("change-requests"));
        assert!(!lite.is_domain_enabled("labs"));

        // Release Hub v0.5.0 manifest includes legacy aliases (dashboard-v2, onboarding, provision,
        // conversation-delivery) and deprecated panel (settings-runtime). They must canonicalize
        // cleanly without collapsing into fail-closed-invalid-config.
        let v050 = StencilPolicy::from_layers(
            StencilLayerInput::default(),
            StencilLayerInput {
                stencil_id: Some("lite-observe-alert"),
                enabled: Some("audit,dashboard,dashboard-v2,live,onboarding,provision,conversation-delivery,rules,settings-general"),
                disabled: Some("code-security,labs,settings-runtime"),
                enforce: Some("1"),
                ..StencilLayerInput::default()
            },
        )
        .expect("v0.5.0 legacy aliases canonicalize cleanly");
        assert!(v050.active);
        assert!(v050.is_panel_enabled("resources"));
        assert!(v050.is_panel_enabled("settings-scope"));
        assert!(v050.is_panel_enabled("settings-provision"));
        assert!(v050.is_panel_enabled("settings-integrations"));
        assert!(!v050.is_panel_enabled("code-security"));

        // Profile JSON envelope works and intersects with compile-time exclusions.
        let prof_json = r#"{"stencil":{"stencil_id":"custom-sec","enabled_panel_ids":["audit","dashboard","settings-general","rules","code-security"]}}"#;
        let prof = StencilPolicy::from_layers(
            StencilLayerInput {
                disabled: Some("code-security"),
                ..StencilLayerInput::default()
            },
            StencilLayerInput {
                profile_json: Some(prof_json),
                ..StencilLayerInput::default()
            },
        )
        .expect("profile JSON intersects with compile layer");
        assert_eq!(prof.stencil_id.as_deref(), Some("custom-sec"));
        assert!(prof.is_panel_enabled("rules"));
        assert!(!prof.is_panel_enabled("code-security"));

        assert!(lite.is_watermark_free_lite());
        assert!(v050.is_watermark_free_lite());
        assert!(prof.is_watermark_free_lite());
        assert!(!StencilPolicy::unscoped().is_watermark_free_lite());

        let ent = StencilPolicy::from_layers(
            StencilLayerInput::default(),
            StencilLayerInput {
                edition: Some("full-enterprise"),
                enforce: Some("1"),
                ..StencilLayerInput::default()
            },
        )
        .expect("enterprise edition resolves");
        assert!(!ent.is_watermark_free_lite());

        let elevated = StencilPolicy::from_layers(
            StencilLayerInput::default(),
            StencilLayerInput {
                stencil_id: Some("lite-observe-alert"),
                enabled: Some("audit,dashboard,settings-general,hil-queue"),
                enforce: Some("1"),
                ..StencilLayerInput::default()
            },
        )
        .expect("elevated custom stencil resolves");
        assert!(!elevated.is_watermark_free_lite());
    }
}
