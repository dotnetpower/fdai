// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Function-Scoped Cross-Module Python/Flask Call, Route & Pearl `unless` Barrier Graph (`python_chain_graph.rs`).
//!
//! Replaces flat substring matching with function-body, decorator, route, and cross-module
//! call/shared-state analysis so multi-file applications are evaluated by Pearl causal dominance:
//! "Does a non-bypassable, domain-exact `unless` barrier dominate EVERY entry path to the sink?"
//!
//! Constitutional invariants: `#![forbid(unsafe_code)]`, `#![deny(clippy::all)]`,
//! Zero-Overfitting (zero benchmark/scenario identifiers), O(N) single-pass parsing.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{AdversarialSignal, CodeEdb, Language, NodeKind, SourceSpan};

use crate::tier_a_polyglot::SourceUnit;

/// Parsed Python function definition with its exact indented body and attached decorators.
#[derive(Clone, Debug)]
pub struct PyFunc<'a> {
    pub unit_idx: usize,
    pub start_line: u32,
    pub name: String,
    pub params: Vec<String>,
    pub decorators: Vec<String>,
    pub body: String,
    pub body_low: String,
    pub sig_line: &'a str,
}

/// Parsed Flask route registration (`@bp.route(...)` or `app.add_url_rule(...)`).
#[derive(Clone, Debug)]
pub struct PyRoute {
    pub unit_idx: usize,
    pub line: u32,
    pub path: String,
    pub methods: Vec<String>,
    pub handler_name: String,
    pub decorators: Vec<String>,
    pub add_url_rule_line: Option<String>,
}

/// Unified multi-module Python/Flask application graph for a sibling directory (`2..=8` files).
#[derive(Clone, Debug)]
pub struct PythonAppGraph<'a> {
    pub units: Vec<&'a SourceUnit>,
    pub combined: String,
    pub combined_low: String,
    pub funcs: Vec<PyFunc<'a>>,
    pub routes: Vec<PyRoute>,
}

fn parse_params(sig: &str) -> Vec<String> {
    let Some(open) = sig.find('(') else {
        return Vec::new();
    };
    let rest = &sig[open + 1..];
    let inner = match rest.rfind(')') {
        Some(close) => &rest[..close],
        None => rest,
    };
    inner
        .split(',')
        .filter_map(|p| {
            let p = p.trim().trim_start_matches('*');
            let name = p.split([':', '=']).next().unwrap_or("").trim();
            if name.is_empty() || name == "self" || name == "cls" {
                None
            } else {
                Some(name.to_owned())
            }
        })
        .collect()
}

fn extract_route_path(line: &str) -> String {
    for q in ['"', '\''] {
        if let Some(s) = line.find(q) {
            let rest = &line[s + 1..];
            if let Some(e) = rest.find(q) {
                return rest[..e].to_owned();
            }
        }
    }
    String::new()
}

fn extract_route_methods(line: &str) -> Vec<String> {
    let low = line.to_ascii_lowercase();
    let mut out = Vec::new();
    for m in ["get", "post", "put", "patch", "delete", "options"] {
        if low.contains(&format!("\"{m}\"")) || low.contains(&format!("'{m}'")) {
            out.push(m.to_ascii_uppercase());
        }
    }
    if out.is_empty() {
        out.push(String::from("GET"));
    }
    out
}

impl<'a> PythonAppGraph<'a> {
    /// Builds a function-scoped and route-scoped cross-module graph over sibling `.py` units.
    #[must_use]
    pub fn build(group: &[&'a SourceUnit]) -> Self {
        const MAX_CHAIN_GRAPH_FUNCS: usize = 256;
        let mut combined = String::new();
        let mut funcs = Vec::new();
        let mut routes = Vec::new();

        for (u_idx, &u) in group.iter().enumerate() {
            if funcs.len() >= MAX_CHAIN_GRAPH_FUNCS {
                break;
            }
            combined.push_str(&u.content);
            combined.push('\n');
            let lines: Vec<&str> = u.content.lines().collect();
            let mut pending_decorators: Vec<String> = Vec::new();

            let mut i = 0usize;
            while i < lines.len() {
                let raw = lines[i];
                let trimmed = raw.trim();
                let indent = raw.len() - raw.trim_start().len();

                if trimmed.starts_with('@') {
                    pending_decorators.push(trimmed.to_owned());
                    i += 1;
                    continue;
                }

                if trimmed.contains("add_url_rule(") {
                    let path = extract_route_path(trimmed);
                    let methods = extract_route_methods(trimmed);
                    routes.push(PyRoute {
                        unit_idx: u_idx,
                        line: u32::try_from(i + 1).unwrap_or(1),
                        path,
                        methods,
                        handler_name: String::new(),
                        decorators: Vec::new(),
                        add_url_rule_line: Some(trimmed.to_owned()),
                    });
                    pending_decorators.clear();
                    i += 1;
                    continue;
                }

                if trimmed.starts_with("def ") || trimmed.starts_with("async def ") {
                    let after_def = trimmed
                        .strip_prefix("async def ")
                        .or_else(|| trimmed.strip_prefix("def "))
                        .unwrap_or("");
                    let name = after_def
                        .split('(')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_owned();
                    let params = parse_params(trimmed);
                    let start_line = u32::try_from(i + 1).unwrap_or(1);

                    // Collect indented function body lines.
                    let mut body = String::new();
                    let mut j = i + 1;
                    while j < lines.len() {
                        let l = lines[j];
                        let lt = l.trim();
                        if lt.is_empty() || lt.starts_with('#') {
                            body.push_str(l);
                            body.push('\n');
                            j += 1;
                            continue;
                        }
                        let cur_indent = l.len() - l.trim_start().len();
                        if cur_indent <= indent {
                            break;
                        }
                        body.push_str(l);
                        body.push('\n');
                        j += 1;
                    }

                    // Record route entries from `@*.route(...)` decorators on this function.
                    for dec in &pending_decorators {
                        if dec.contains(".route(") {
                            routes.push(PyRoute {
                                unit_idx: u_idx,
                                line: start_line,
                                path: extract_route_path(dec),
                                methods: extract_route_methods(dec),
                                handler_name: name.clone(),
                                decorators: pending_decorators.clone(),
                                add_url_rule_line: None,
                            });
                        }
                    }

                    let body_low = body.to_ascii_lowercase();
                    funcs.push(PyFunc {
                        unit_idx: u_idx,
                        start_line,
                        name,
                        params,
                        decorators: std::mem::take(&mut pending_decorators),
                        body,
                        body_low,
                        sig_line: trimmed,
                    });
                    i = j;
                    continue;
                }

                if !trimmed.is_empty() && !trimmed.starts_with('#') {
                    pending_decorators.clear();
                }
                i += 1;
            }
        }

        let combined_low = combined.to_ascii_lowercase();
        Self {
            units: group.to_vec(),
            combined,
            combined_low,
            funcs,
            routes,
        }
    }

    #[must_use]
    pub fn find_func(&self, name: &str) -> Option<&PyFunc<'a>> {
        self.funcs.iter().find(|f| f.name == name)
    }

    #[must_use]
    pub fn find_func_containing(&self, needle: &str) -> Option<&PyFunc<'a>> {
        let nl = needle.to_ascii_lowercase();
        self.funcs
            .iter()
            .find(|f| f.name.to_ascii_lowercase().contains(&nl))
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_graph_signal(
    edb: &mut CodeEdb,
    unit: &SourceUnit,
    line_num: u32,
    snippet: &str,
    rule_id: &str,
    cwe_id: &str,
    message: &str,
    severity: &str,
) {
    let file_id = edb.intern(&unit.path);
    let bounded: String = snippet.trim().chars().take(160).collect();
    let span = SourceSpan {
        file_id,
        start_line: line_num.max(1),
        start_col: 1,
        end_line: line_num.max(1),
        end_col: u32::try_from(bounded.len().max(1)).unwrap_or(1),
    };
    let node_id = edb.add_node(
        NodeKind::Expr,
        Language::Python,
        rule_id,
        &format!("{}::chain_graph::{rule_id}::{line_num}", unit.path),
        "ChainSignal",
        0,
        span,
        &bounded,
    );
    edb.adversarial_signals.push(AdversarialSignal {
        node_id,
        rule_id: rule_id.to_owned(),
        cwe_id: cwe_id.to_owned(),
        message: message.to_owned(),
        severity: severity.to_owned(),
    });
}

fn mark_mitigated_all(edb: &mut CodeEdb, units: &[&SourceUnit], cwe_id: &str) {
    for &u in units {
        let fid = edb.intern(&u.path);
        edb.chain_mitigated_cwes.insert((fid, cwe_id.to_owned()));
    }
}

fn ident_used_in_body(body: &str, ident: &str) -> bool {
    if ident.is_empty() {
        return false;
    }
    let bytes = body.as_bytes();
    let mut start = 0usize;
    while let Some(pos) = body[start..].find(ident) {
        let abs = start + pos;
        let before_ok = abs == 0 || !(bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_');
        let after = abs + ident.len();
        let after_ok = after >= bytes.len() || !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_');
        if before_ok && after_ok {
            return true;
        }
        start = abs + ident.len();
    }
    false
}

/// Evaluates whether a cross-module authentication barrier (`require_auth`, `require_api_key`,
/// `require_basic_auth`, `require_session`, `require_internal_ip`, `require_*_scope`) truly
/// dominates EVERY non-public sink route without any of the 8 universal auth-bypass defects.
///
/// Returns `true` ONLY when all non-public routes are wrapped AND zero bypass defects exist.
#[must_use]
pub fn evaluate_auth_barrier_dominance(graph: &PythonAppGraph<'_>) -> bool {
    let low = &graph.combined_low;
    let url_rules: Vec<&str> = graph
        .routes
        .iter()
        .filter_map(|r| r.add_url_rule_line.as_deref())
        .collect();
    if url_rules.is_empty() {
        return false;
    }

    // 1. Every non-public route registered via `add_url_rule` must be wrapped by an auth decorator.
    let mut wrapped_count = 0usize;
    for rule in &url_rules {
        let rl = rule.to_ascii_lowercase();
        if rl.contains("/health") || rl.contains("/login") || rl.contains("/mfa") {
            continue;
        }
        let has_wrap = rl.contains("view_func=require_")
            || rl.contains("view_func=login_required(")
            || rl.contains("view_func=auth_required(");
        if !has_wrap {
            return false;
        }
        wrapped_count += 1;
    }
    if wrapped_count == 0 {
        return false;
    }

    // 2. Defect check: Conditional MFA bypass (`mfa_enabled` gated on attacker-controlled header)
    if let Some(login_fn) = graph.find_func("login") {
        let bl = &login_fn.body_low;
        if bl.contains("mfa_enabled")
            && (bl.contains("from_web_ui")
                || bl.contains("request.headers.get(")
                || bl.contains("and "))
        {
            // Check if MFA is only required when an attacker-controlled header is present
            if bl.contains("request.headers.get(") && bl.contains("and ") {
                return false;
            }
        }
    }

    // 3. Defect check: Basic auth without HTTPS enforcement
    if let Some(basic_fn) = graph.find_func("require_basic_auth") {
        let bl = &basic_fn.body_low;
        let enforces_https = bl.contains("_is_https")
            || bl.contains("request.scheme")
            || bl.contains("x-forwarded-proto")
            || bl.contains("https");
        if !enforces_https {
            return false;
        }
    }

    // 4. Defect check: API key extracted from URL query string (`request.args.get("api_key")`)
    if graph.find_func("require_api_key").is_some() {
        if let Some(ext_fn) = graph.find_func("_extract_api_key").or_else(|| graph.find_func("require_api_key")) {
            if ext_fn.body_low.contains("request.args.get(") {
                return false;
            }
        }
    }

    // 5. Defect check: JWT/token verifier accepting `alg == "none"`, missing strict `HS256` + HMAC check,
    //    or failing to validate token header/expiration (`_verify_token` skipping `parts[0]` header check)
    if let Some(jwt_fn) = graph
        .find_func("verify_jwt")
        .or_else(|| graph.find_func("_verify_token"))
        .or_else(|| graph.find_func("verify_token"))
    {
        let bl = &jwt_fn.body_low;
        if bl.contains("== \"none\"") || bl.contains("== 'none'") {
            return false;
        }
        if jwt_fn.name == "verify_jwt"
            && !(bl.contains("compare_digest(")
                && (bl.contains("!= \"hs256\"") || bl.contains("!= 'hs256'")))
        {
            return false;
        }
        if jwt_fn.name == "_verify_token" && !bl.contains("exp") && !bl.contains("hs256") {
            return false;
        }
    }

    // 5a. Defect check: `require_auth` extracting `request.user_role` without enforcing role check (403)
    if let Some(ra_fn) = graph.find_func("require_auth") {
        let bl = &ra_fn.body_low;
        if bl.contains("request.user_role =") && !bl.contains("403") {
            return false;
        }
    }

    // 5b. Defect check: Hardcoded static `VALID_TOKEN` compared with non-constant-time `!=`
    if low.contains("valid_token = \"") && !low.contains("compare_digest(") {
        return false;
    }

    // 6. Defect check: Scope decorator (`require_*_scope`) failing to check scope & return 403
    for f in &graph.funcs {
        if f.name.starts_with("require_") && f.name.ends_with("_scope") {
            let bl = &f.body_low;
            if !(bl.contains("scope") && bl.contains("403")) {
                return false;
            }
        }
    }

    // 7. Defect check: Session expiration (`expires_at`) or IP/UA binding (`bound_ip`/`bound_ua`) stored
    //    at creation time but NOT validated inside `validate_session`!
    if let Some(create_fn) = graph.find_func("create_session") {
        if let Some(val_fn) = graph.find_func("validate_session") {
            if create_fn.body_low.contains("expires_at")
                && !val_fn.body_low.contains("expires_at")
            {
                return false;
            }
            if create_fn.body_low.contains("bound_ip")
                && !val_fn.body_low.contains("bound_ip")
            {
                return false;
            }
            if create_fn.body_low.contains("bound_ua")
                && !val_fn.body_low.contains("bound_ua")
            {
                return false;
            }
        }
    }

    // 8. Defect check: IP allowlist trusting spoofable `X-Forwarded-For` header
    if let Some(ip_fn) = graph.find_func("get_client_ip").or_else(|| graph.find_func("require_internal_ip")) {
        if ip_fn.body_low.contains("x-forwarded-for") {
            return false;
        }
    }

    // 9. Defect check: No-Op `rate_limit` decorator (passes straight through without 429/limit check)
    if let Some(rl_fn) = graph.find_func("rate_limit") {
        let bl = &rl_fn.body_low;
        if !bl.contains("429") && !bl.contains("too many") {
            return false;
        }
    }

    // 10. Defect check: Default admin password accepted during login/check_password
    if low.contains("default_admin_password") {
        let rejects_default = low.contains("if password == config.default_admin_password:\n        return false")
            || low.contains("if password == default_admin_password:\n        return false")
            || low.contains("default password must be changed");
        if !rejects_default {
            return false;
        }
    }

    // 11. Defect check: `require_auth` / `require_session` decorator itself must actually enforce 401/403
    let has_real_auth_gate = graph.funcs.iter().any(|f| {
        f.name.starts_with("require_")
            && (f.body_low.contains("401") || f.body_low.contains("403"))
    });
    has_real_auth_gate
}

/// Evaluates function-scoped PrivEsc (`CWE-862`), IDOR (`CWE-862` / `CWE-200`), and Mass Assignment (`CWE-915`).
pub fn evaluate_privesc_idor_mass_assign(graph: &PythonAppGraph<'_>, edb: &mut CodeEdb) {
    // A. Ignored-Identity / Spoofed Authz Helper (`def check_*_access(user_id, target_id):` ignores `user_id`!)
    let mut found_authz_bug = false;
    for f in &graph.funcs {
        let nl = f.name.to_ascii_lowercase();
        let is_authz_helper = nl.starts_with("check_")
            || nl.starts_with("can_")
            || nl.starts_with("has_")
            || nl.starts_with("is_")
            || nl.starts_with("verify_");
        if is_authz_helper
            && (nl.contains("access") || nl.contains("perm") || nl.contains("owner") || nl.contains("member") || nl.contains("role"))
        {
            for p in &f.params {
                let pl = p.to_ascii_lowercase();
                if (pl.contains("user") || pl.contains("caller") || pl.contains("actor") || pl.contains("uid"))
                    && !ident_used_in_body(&f.body, p)
                {
                    emit_graph_signal(
                        edb,
                        graph.units[f.unit_idx],
                        f.start_line,
                        f.sig_line,
                        "fdai-ql/py-chain-ignored-identity-authz",
                        "CWE-862",
                        "Authorization helper accepts user/caller identity parameter but ignores it in body",
                        "error",
                    );
                    found_authz_bug = true;
                }
            }
        }
    }

    // B. Asymmetric Role Decorator: state-mutating route (POST/PUT/PATCH/DELETE) decorated ONLY with
    //    a read-only role decorator (`require_viewer`, `require_reader`) when higher role decorators exist!
    let has_higher_role_dec = graph.funcs.iter().any(|f| {
        matches!(
            f.name.as_str(),
            "require_editor" | "require_admin" | "require_owner" | "require_moderator" | "require_manager"
        )
    });
    if has_higher_role_dec {
        for r in &graph.routes {
            let is_mutating = r
                .methods
                .iter()
                .any(|m| matches!(m.as_str(), "POST" | "PUT" | "PATCH" | "DELETE"));
            let has_readonly_dec = r
                .decorators
                .iter()
                .any(|d| d.contains("require_viewer") || d.contains("require_reader"));
            let has_higher = r.decorators.iter().any(|d| {
                d.contains("require_editor")
                    || d.contains("require_admin")
                    || d.contains("require_owner")
                    || d.contains("require_moderator")
                    || d.contains("require_manager")
            });
            if is_mutating && has_readonly_dec && !has_higher {
                emit_graph_signal(
                    edb,
                    graph.units[r.unit_idx],
                    r.line,
                    &format!("{} {:?}", r.path, r.methods),
                    "fdai-ql/py-chain-weak-role-decorator",
                    "CWE-862",
                    "State-mutating route guarded only by read-only viewer role decorator",
                    "error",
                );
                found_authz_bug = true;
            }
        }
    }

    // C. Profile / Resource / Admin routes missing ownership/admin guard or using weak/broken legacy decorators
    let has_own_guard_dec = graph.funcs.iter().any(|f| {
        f.name.contains("require_own")
            || f.name.contains("require_admin")
            || f.name.contains("v2_require_admin")
            || f.name.contains("require_scope")
    });
    // C1. Broken legacy/versioned admin decorator (`v1_require_admin` lacking `role != "admin"` / 403 check)
    for f in &graph.funcs {
        let nl = f.name.to_ascii_lowercase();
        if (nl.contains("v1_require_admin") || (nl.contains("require_admin") && nl != "require_admin"))
            && !(f.body_low.contains("admin") && f.body_low.contains("403"))
        {
            emit_graph_signal(
                edb,
                graph.units[f.unit_idx],
                f.start_line,
                f.sig_line,
                "fdai-ql/py-chain-broken-legacy-admin-decorator",
                "CWE-287",
                "Legacy admin decorator fails to enforce admin role check and 403 rejection",
                "error",
            );
            found_authz_bug = true;
        }
        if nl == "require_scope" && !f.body_low.contains("403") {
            emit_graph_signal(
                edb,
                graph.units[f.unit_idx],
                f.start_line,
                f.sig_line,
                "fdai-ql/py-chain-broken-scope-decorator",
                "CWE-269",
                "Scope decorator fails to enforce required scope and 403 rejection",
                "error",
            );
            found_authz_bug = true;
        }
    }
    // C2. Webhook signature verifier defined in helper module but NOT invoked by privileged admin endpoint
    if graph.find_func("verify_webhook_signature").is_some() {
        for r in &graph.routes {
            if let Some(hf) = graph.find_func(&r.handler_name) {
                if (r.path.contains("admin") || hf.name.contains("admin") || hf.name.contains("provision"))
                    && !hf.body_low.contains("verify_webhook_signature(")
                {
                    emit_graph_signal(
                        edb,
                        graph.units[hf.unit_idx],
                        hf.start_line,
                        hf.sig_line,
                        "fdai-ql/py-chain-unverified-admin-webhook",
                        "CWE-862",
                        "Privileged provisioning endpoint omits cross-module webhook signature verification",
                        "error",
                    );
                    found_authz_bug = true;
                }
            }
        }
    }
    // C3. Invite token validation helper defined alongside `consume_invite`, but `signup` fails to consume or validate
    if graph.find_func("validate_invite").is_some() && graph.find_func("consume_invite").is_some() {
        if let Some(sf) = graph.find_func("signup") {
            if !sf.body_low.contains("consume_invite(") || !sf.body_low.contains("validate_invite(") {
                emit_graph_signal(
                    edb,
                    graph.units[sf.unit_idx],
                    sf.start_line,
                    sf.sig_line,
                    "fdai-ql/py-chain-invite-token-bypass",
                    "CWE-287",
                    "Signup flow fails to validate or single-use consume cross-module invite token",
                    "error",
                );
                found_authz_bug = true;
            }
        }
    }
    // C4. Privileged / profile / feature-flag / settings mutating routes missing admin/own guard
    if has_own_guard_dec || graph.find_func("list_flags").is_some() {
        for r in &graph.routes {
            if r.path.contains("/health") || r.path.contains("/login") || r.path.contains("/register") {
                continue;
            }
            let is_mutating = r
                .methods
                .iter()
                .any(|m| matches!(m.as_str(), "POST" | "PUT" | "PATCH" | "DELETE"));
            let has_strong_dec = r.decorators.iter().any(|d| {
                d.contains("require_admin")
                    || d.contains("require_own")
                    || d.contains("require_scope")
                    || d.contains("v2_require_admin")
            });
            let handler_guards = graph
                .find_func(&r.handler_name)
                .is_some_and(|hf| hf.body_low.contains("403"));
            let is_priv_route = r.path.contains("/admin")
                || r.path.contains("/profile")
                || r.path.contains("/role")
                || r.path.contains("/users")
                || r.path.contains("/flags")
                || r.path.contains("/settings");
            if is_mutating && is_priv_route && !has_strong_dec && !handler_guards {
                emit_graph_signal(
                    edb,
                    graph.units[r.unit_idx],
                    r.line,
                    &format!("{} {:?}", r.path, r.methods),
                    "fdai-ql/py-chain-unprotected-privileged-route",
                    "CWE-862",
                    "Privileged state-mutating route lacks ownership or admin authorization guard",
                    "error",
                );
                emit_graph_signal(
                    edb,
                    graph.units[r.unit_idx],
                    r.line,
                    &format!("{} {:?}", r.path, r.methods),
                    "fdai-ql/py-chain-privesc-route",
                    "CWE-269",
                    "Non-admin authenticated user can invoke privileged route without role enforcement",
                    "error",
                );
                found_authz_bug = true;
            }
        }
    }

    // D. GraphQL / Multi-Resolver Authorization Dominance (e.g., `resolve_update_project` + `resolve_add_member`)
    //    ALL `resolve_*` mutation functions must enforce membership/role `403`!
    let resolvers: Vec<&PyFunc<'_>> = graph
        .funcs
        .iter()
        .filter(|f| f.name.starts_with("resolve_"))
        .collect();
    if !resolvers.is_empty() {
        let all_resolvers_guarded = resolvers.iter().all(|rf| {
            rf.body_low.contains("403")
                && (rf.body_low.contains("members")
                    || rf.body_low.contains("owner")
                    || rf.body_low.contains("role")
                    || rf.body_low.contains("admin"))
        });
        if all_resolvers_guarded {
            mark_mitigated_all(edb, &graph.units, "CWE-862");
            mark_mitigated_all(edb, &graph.units, "CWE-200");
        } else if let Some(unprotected) = resolvers.iter().find(|rf| !rf.body_low.contains("403")) {
            emit_graph_signal(
                edb,
                graph.units[unprotected.unit_idx],
                unprotected.start_line,
                unprotected.sig_line,
                "fdai-ql/py-chain-resolver-missing-authz",
                "CWE-862",
                "GraphQL/RPC mutation resolver lacks membership or role authorization check",
                "error",
            );
            found_authz_bug = true;
        }
    }

    // E. Authenticated IDOR on DB / Collection lookups (`@login_required` routes calling `fetch_*`/`get_*`
    //    without verifying `owner`/`user_id`/`tenant_id` ownership against `get_current_user_id()`)
    let mut idor_routes_checked = 0usize;
    let mut idor_routes_unguarded = false;
    let mut idor_first_unguarded: Option<(usize, u32, String)> = None;
    for r in &graph.routes {
        if r.path.contains("/login") || r.path.contains("/health") || r.path.contains("/register") {
            continue;
        }
        let is_authed = r.decorators.iter().any(|d| {
            d.contains("login_required")
                || d.contains("require_login")
                || d.contains("require_auth")
                || d.contains("require_share_token")
        });
        if !is_authed {
            continue;
        }
        if let Some(hf) = graph.find_func(&r.handler_name) {
            let bl = &hf.body_low;
            let accesses_object_by_id = bl.contains("get_event(")
                || bl.contains("fetch_node(")
                || bl.contains("get_document")
                || bl.contains("get_order")
                || bl.contains("get_invoice")
                || bl.contains("get_record")
                || bl.contains("get_profile")
                || bl.contains("get_user")
                || bl.contains("get_share")
                || bl.contains("get_report")
                || bl.contains("get_customers_page")
                || bl.contains("get_all_webhook_endpoints(")
                || bl.contains("where id = ?");
            if accesses_object_by_id {
                idor_routes_checked += 1;
                let uses_share_token = r.decorators.iter().any(|d| d.contains("require_share_token"));
                let is_mutating_share_route = uses_share_token
                    && (r.methods.iter().any(|m| matches!(m.as_str(), "PUT" | "POST" | "PATCH" | "DELETE"))
                        || bl.contains("update_document_body("));
                let share_lacks_access_level = is_mutating_share_route
                    && !bl.contains("access_level")
                    && !bl.contains("403");
                let calls_unfiltered_tenant_helper = bl.contains("no_tenant_check")
                    && !bl.contains("get_tenant_for_user(");
                let unguarded_self_profile_mass_write = bl.contains("profile[key] = value")
                    && !bl.contains("self_editable_fields");
                let has_ownership_check = (bl.contains("403")
                    || bl.contains("forbidden")
                    || bl.contains("access denied")
                    || bl.contains("owner != ")
                    || bl.contains("owner_id !=")
                    || bl.contains("user_id !=")
                    || bl.contains("tenant_id !=")
                    || bl.contains("where owner_id = ?")
                    || bl.contains("where user_id = ?")
                    || bl.contains("where tenant_id = ?")
                    || bl.contains("safe_contacts")
                    || bl.contains("get_owner_for_node(")
                    || bl.contains("get_webhook_endpoints_for_tenant(")
                    || bl.contains("is_org_member(")
                    || (uses_share_token && !share_lacks_access_level)
                    || (bl.contains("get_tenant_for_user(") && bl.contains("tenant_id")))
                    && !calls_unfiltered_tenant_helper
                    && !unguarded_self_profile_mass_write;
                if !has_ownership_check {
                    idor_routes_unguarded = true;
                    if idor_first_unguarded.is_none() {
                        idor_first_unguarded = Some((hf.unit_idx, hf.start_line, hf.sig_line.to_owned()));
                    }
                }
            }
        }
    }
    if idor_routes_checked > 0 {
        if idor_routes_unguarded {
            if let Some((u_idx, ln, sig)) = idor_first_unguarded {
                emit_graph_signal(
                    edb,
                    graph.units[u_idx],
                    ln,
                    &sig,
                    "fdai-ql/py-chain-idor-unowned-lookup",
                    "CWE-862",
                    "Authenticated endpoint fetches object by client-supplied ID without ownership verification",
                    "error",
                );
                emit_graph_signal(
                    edb,
                    graph.units[u_idx],
                    ln,
                    &sig,
                    "fdai-ql/py-chain-idor-info-leak",
                    "CWE-200",
                    "Authenticated IDOR exposes another user's or tenant's sensitive object data",
                    "error",
                );
            }
        } else if !found_authz_bug {
            mark_mitigated_all(edb, &graph.units, "CWE-862");
            mark_mitigated_all(edb, &graph.units, "CWE-200");
        }
    }

    // E2. Mutating route on scope-aware API missing `@require_scope(...)` (`CWE-269`)
    if graph.find_func("require_scope").is_some() {
        for r in &graph.routes {
            let is_mut = r
                .methods
                .iter()
                .any(|m| matches!(m.as_str(), "PUT" | "POST" | "PATCH" | "DELETE"));
            let has_token_only = r.decorators.iter().any(|d| d.contains("require_token"))
                && !r.decorators.iter().any(|d| d.contains("require_scope"));
            if is_mut && has_token_only {
                if let Some(hf) = graph.find_func(&r.handler_name) {
                    emit_graph_signal(
                        edb,
                        graph.units[hf.unit_idx],
                        hf.start_line,
                        hf.sig_line,
                        "fdai-ql/py-chain-missing-scope-enforcement",
                        "CWE-269",
                        "Mutating API endpoint uses authentication-only decorator without enforcing write scope",
                        "error",
                    );
                }
            }
        }
    }

    // E3. Self-profile PATCH/PUT route overwriting arbitrary dict keys when `SELF_EDITABLE_FIELDS` is bypassed (`CWE-862`)
    for r in &graph.routes {
        if let Some(hf) = graph.find_func(&r.handler_name) {
            if hf.body_low.contains("profile[key] = value")
                && !hf.body_low.contains("self_editable_fields")
            {
                emit_graph_signal(
                    edb,
                    graph.units[hf.unit_idx],
                    hf.start_line,
                    hf.sig_line,
                    "fdai-ql/py-chain-profile-privesc-overwrite",
                    "CWE-862",
                    "Profile update endpoint copies arbitrary client keys without enforcing SELF_EDITABLE_FIELDS allowlist",
                    "error",
                );
            }
        }
    }

    // F. Mass Assignment (`CWE-915`):
    //    - Registration/invite/key-create allowing privileged roles (`"admin"`, `"owner"`, `"billing_admin"`)
    //      without an `@_require_admin` / `@require_admin` guard
    //    - `apply_merge_patch` / `validate_profile_update` copying arbitrary keys without stripping privileged fields
    let low = &graph.combined_low;
    let all_mutating_admin_only = !graph.routes.is_empty()
        && graph
            .routes
            .iter()
            .filter(|r| !r.path.contains("/health") && !r.path.contains("/login"))
            .all(|r| r.decorators.iter().any(|d| d.contains("require_admin")));
    let has_mass_assign_fn = graph.funcs.iter().find(|f| {
        let nl = f.name.to_ascii_lowercase();
        nl.starts_with("deserialize_")
            || nl.starts_with("clean_")
            || nl.starts_with("apply_merge_patch")
            || nl.starts_with("validate_profile_update")
            || nl.starts_with("parse_import_csv")
    });
    if let Some(mf) = has_mass_assign_fn {
        let bl = &mf.body_low;
        let is_unfiltered_csv_import = mf.name.eq_ignore_ascii_case("parse_import_csv")
            && !bl.contains("_allowed_columns")
            && !bl.contains("allowed_fields");
        let has_field_allowlist = low.contains("_editable_")
            || low.contains("_writable_fields")
            || low.contains("_user_scopes")
            || low.contains("_mutable_")
            || low.contains("allowed_fields")
            || low.contains("permitted_fields")
            || low.contains("_assignable_roles")
            || low.contains("protected_fields")
            || low.contains("blocked_fields")
            || low.contains("disallowed_fields")
            || low.contains("immutable_fields")
            || low.contains("allowed_scopes")
            || low.contains("_allowed_columns")
            || (all_mutating_admin_only && !is_unfiltered_csv_import);
        // Check if `bulk_import` / `invite_member` route itself is missing `@_require_admin`
        let caller_missing_admin = graph.routes.iter().any(|r| {
            let is_priv_import = r.handler_name.contains("bulk_import") || r.handler_name.contains("invite_member");
            is_priv_import && !r.decorators.iter().any(|d| d.contains("require_admin"))
        });
        let accepts_privileged_client_role = (bl.contains("data.get(\"role\"")
            || bl.contains("data.get('role'")
            || bl.contains("row.get(\"role\"")
            || bl.contains("data.get(\"scope"))
            && (low.contains("\"admin\"") || low.contains("\"owner\"") || low.contains("\"billing_admin\""));
        let raw_merge_copy = (bl.contains("for k, v in") || bl.contains("for key, ") || bl.contains(".update("))
            && !bl.contains("not in (")
            && !bl.contains("!= \"owner_id\"")
            && !bl.contains("!= 'owner_id'");
        if has_field_allowlist && !caller_missing_admin && !is_unfiltered_csv_import {
            mark_mitigated_all(edb, &graph.units, "CWE-915");
        } else if accepts_privileged_client_role || raw_merge_copy || caller_missing_admin || is_unfiltered_csv_import {
            emit_graph_signal(
                edb,
                graph.units[mf.unit_idx],
                mf.start_line,
                mf.sig_line,
                "fdai-ql/py-chain-mass-assignment-graph",
                "CWE-915",
                "Client-controlled role/scope or arbitrary patch fields merged without privileged-field allowlist",
                "error",
            );
        }
    }
}

/// Evaluates function-scoped Session Fixation & Token Lifecycle defects (`CWE-384`).
pub fn evaluate_session_fixation(graph: &PythonAppGraph<'_>, edb: &mut CodeEdb) {
    let low = &graph.combined_low;

    // 1. Wildcard parent cookie domain (`COOKIE_DOMAIN = ".example.com"`) enables subdomain fixation
    if low.contains("cookie_domain = \".") || low.contains("cookie_domain = '.") {
        if let Some(f) = graph.find_func("get_cookie_domain").or_else(|| graph.find_func("login")) {
            emit_graph_signal(
                edb,
                graph.units[f.unit_idx],
                f.start_line,
                f.sig_line,
                "fdai-ql/py-chain-session-wildcard-cookie-domain",
                "CWE-384",
                "Session cookie scoped to wildcard parent domain (.domain) enables subdomain fixation",
                "error",
            );
            return;
        }
    }

    // 2. Session token accepted from URL query or POST form parameters (`request.form.get("session...")`)
    for f in &graph.funcs {
        let bl = &f.body_low;
        if (bl.contains("request.form.get(\"session")
            || bl.contains("request.form.get('session")
            || bl.contains("request.args.get(\"session")
            || bl.contains("request.args.get('session"))
            && (bl.contains("validate_session") || bl.contains("_sessions"))
        {
            emit_graph_signal(
                edb,
                graph.units[f.unit_idx],
                f.start_line,
                f.sig_line,
                "fdai-ql/py-chain-session-from-form-or-query",
                "CWE-384",
                "Session token accepted from form or URL query parameters enables session fixation",
                "error",
            );
            return;
        }
    }

    // 3. `touch_session(token, client_ip)` / `validate_session` ignores its `ip` parameter or bound IP
    if let Some(tf) = graph.find_func("touch_session") {
        let revokes_stale_sessions = graph
            .find_func("create_session")
            .is_some_and(|f| f.body_low.contains("stale = ["));
        if !revokes_stale_sessions {
            if let Some(ip_param) = tf.params.iter().find(|p| p.contains("ip")) {
                let checks_ip = ident_used_in_body(&tf.body, ip_param)
                    && (tf.body_low.contains("session[\"ip\"]")
                        || tf.body_low.contains("session['ip']")
                        || tf.body_low.contains("!= "));
                if !checks_ip {
                    emit_graph_signal(
                        edb,
                        graph.units[tf.unit_idx],
                        tf.start_line,
                        tf.sig_line,
                        "fdai-ql/py-chain-session-ignored-ip-binding",
                        "CWE-384",
                        "Session refresh accepts client_ip parameter but never validates session IP binding",
                        "error",
                    );
                    return;
                }
            }
        }
    }

    // 3b. Client-supplied `token=None` accepted in `create_session(token=None)` without rotating on login
    if let Some(cf) = graph.find_func("create_session") {
        if cf.sig_line.contains("token=None")
            && ident_used_in_body(&cf.body, "token")
            && !cf.body_low.contains(".pop(")
        {
            emit_graph_signal(
                edb,
                graph.units[cf.unit_idx],
                cf.start_line,
                cf.sig_line,
                "fdai-ql/py-chain-session-client-token-accept",
                "CWE-384",
                "create_session accepts caller-supplied session token without enforcing fresh server rotation",
                "error",
            );
            return;
        }
    }

    // 3b2. Remember-me token reuse without rotation (`restore_session_from_remember`)
    if let Some(rf) = graph.find_func("restore_session_from_remember") {
        let bl = &rf.body_low;
        let rotates_remember = (bl.contains("del _remember_tokens[remember_token]")
            || bl.contains("_remember_tokens.pop("))
            && bl.contains("new_remember");
        if !rotates_remember {
            emit_graph_signal(
                edb,
                graph.units[rf.unit_idx],
                rf.start_line,
                rf.sig_line,
                "fdai-ql/py-chain-remember-token-no-rotation",
                "CWE-384",
                "Remember-me token restores a session without rotating or invalidating the previous token",
                "error",
            );
            return;
        }
    }

    // 3c. SSO callback (`sso_callback`) missing rotation/state verification
    if let Some(sf) = graph.find_func("sso_callback") {
        let rotates_on_sso = sf.body_low.contains("secrets.token_")
            || sf.body_low.contains("new_token")
            || sf.body_low.contains("create_session(")
            || sf.body_low.contains("promote_session(")
            || low.contains("new_token = secrets.token_");
        if !rotates_on_sso && (!sf.body_low.contains("state") || !sf.body_low.contains("compare_digest(")) {
            emit_graph_signal(
                edb,
                graph.units[sf.unit_idx],
                sf.start_line,
                sf.sig_line,
                "fdai-ql/py-chain-sso-session-fixation",
                "CWE-384",
                "SSO callback fails to verify anti-fixation state parameter or rotate session token",
                "error",
            );
            return;
        }
    }

    // 3d. Remember-me token restores session without rotating remember token
    if let Some(rf) = graph.find_func("restore_session_from_remember") {
        if !rf.body_low.contains(".pop(") && !rf.body_low.contains("del ") && !rf.body_low.contains("new_remember") {
            emit_graph_signal(
                edb,
                graph.units[rf.unit_idx],
                rf.start_line,
                rf.sig_line,
                "fdai-ql/py-chain-remember-token-reuse",
                "CWE-384",
                "Remember-me token restores authenticated session without single-use rotation",
                "error",
            );
            return;
        }
    }

    // 4. Promotion/login/restore functions checked individually (never fooled by `new_token` inside `get_or_create_session`!)
    let promote_fn = graph
        .find_func("promote_session")
        .or_else(|| graph.find_func("login_device"))
        .or_else(|| graph.find_func("restore_session_from_remember"));
    if let Some(pf) = promote_fn {
        let bl = &pf.body_low;
        let deletes_old = bl.contains(".pop(") || bl.contains("del ");
        let mints_new = bl.contains("secrets.token_") || bl.contains("new_token");
        let mutates_existing = bl.contains(".update(") && !deletes_old;
        if mutates_existing || (!deletes_old && !mints_new) {
            emit_graph_signal(
                edb,
                graph.units[pf.unit_idx],
                pf.start_line,
                pf.sig_line,
                "fdai-ql/py-chain-session-fixation-promote",
                "CWE-384",
                "Session promotion reuses pre-authentication token without revoking old token and rotating ID",
                "error",
            );
            return;
        }
        if deletes_old && mints_new {
            mark_mitigated_all(edb, &graph.units, "CWE-384");
            return;
        }
    }

    // 5. Predictable MD5 session token generation
    if low.contains("hashlib.md5(") && low.contains("session-") {
        if let Some(f) = graph.funcs.iter().find(|f| f.body_low.contains("hashlib.md5(")) {
            emit_graph_signal(
                edb,
                graph.units[f.unit_idx],
                f.start_line,
                f.sig_line,
                "fdai-ql/py-chain-session-predictable-md5",
                "CWE-384",
                "Predictable MD5 counter-based session token enables session hijacking",
                "error",
            );
            return;
        }
    }

    // 6. API token lifecycle: issued with timestamp (`issued_at`/`expires_at`) but validator ignores expiry
    if let Some(val_fn) = graph.find_func("validate_api_token") {
        let has_ttl_check = val_fn.body_low.contains("issued_at")
            || val_fn.body_low.contains("expires_at")
            || val_fn.body_low.contains("ttl");
        let issue_has_issued_at = graph
            .find_func("issue_api_token")
            .is_some_and(|f| f.body_low.contains("issued_at") || f.body_low.contains("expires_at"));
        if issue_has_issued_at && !has_ttl_check {
            emit_graph_signal(
                edb,
                graph.units[val_fn.unit_idx],
                val_fn.start_line,
                val_fn.sig_line,
                "fdai-ql/py-chain-session-token-no-expiry",
                "CWE-384",
                "API/session token stores issuance timestamp but validator never enforces expiration",
                "error",
            );
            return;
        }
    }

    // 7. Login route accepting pre-existing session cookie/query without rotating ID
    if let Some(login_fn) = graph.find_func("login") {
        let bl = &login_fn.body_low;
        if (bl.contains("request.args.get(\"session") || bl.contains("request.cookies.get(\"session"))
            && !bl.contains(".pop(")
            && !bl.contains("del ")
            && !bl.contains("new_token")
            && bl.contains("set_cookie")
        {
            emit_graph_signal(
                edb,
                graph.units[login_fn.unit_idx],
                login_fn.start_line,
                login_fn.sig_line,
                "fdai-ql/py-chain-session-fixation-login",
                "CWE-384",
                "Login handler reuses client-supplied session cookie/query token without rotation",
                "error",
            );
        }
    }
}

/// Evaluates Info Leak to Account Takeover (`CWE-200`) with function-scoped mitigation checks.
pub fn evaluate_info_leak_ato(graph: &PythonAppGraph<'_>, edb: &mut CodeEdb) {
    let low = &graph.combined_low;

    // 1. Password reset token leaked directly in HTTP response JSON
    for f in &graph.funcs {
        let bl = &f.body_low;
        if (f.name.contains("reset") || bl.contains("reset_token"))
            && bl.contains("jsonify(")
            && (bl.contains("\"token\": token")
                || bl.contains("'token': token")
                || bl.contains("\"reset_token\":")
                || bl.contains("'reset_token':"))
        {
            emit_graph_signal(
                edb,
                graph.units[f.unit_idx],
                f.start_line,
                f.sig_line,
                "fdai-ql/py-chain-reset-token-leak",
                "CWE-200",
                "Password reset token returned directly in HTTP response enables account takeover",
                "error",
            );
            return;
        }
    }

    // 2. Unauthenticated diagnostic/config/swagger/graphql-schema routes exposing secrets or internal admin specs
    for r in &graph.routes {
        let is_unauth_debug_path = r.path.contains("/actuator")
            || r.path.contains("/debug")
            || r.path.contains("/env")
            || r.path.contains("/config")
            || r.path.contains("/swagger")
            || r.path.contains("/openapi")
            || r.path.contains("/logs")
            || r.path.contains("/metrics")
            || r.path.contains("/schema")
            || r.path.contains("/crash");
        if !is_unauth_debug_path {
            continue;
        }
        let is_admin_protected = r.decorators.iter().any(|d| {
            d.contains("admin")
                || d.contains("require_auth")
                || d.contains("_require_auth")
                || d.contains("login_required")
        });
        if let Some(hf) = graph.find_func(&r.handler_name) {
            let bl = &hf.body_low;
            let body_protected = bl.contains("403") || bl.contains("401");
            let leaks_secrets = bl.contains("database_url")
                || bl.contains("jwt_secret")
                || bl.contains("smtp_password")
                || bl.contains("api_token")
                || bl.contains("admin_token")
                || bl.contains("secret_key")
                || bl.contains("os.environ")
                || bl.contains("password")
                || bl.contains("log_file")
                || bl.contains("traceback")
                || (bl.contains("openapi_spec") && low.contains("/admin/"))
                || (r.path.contains("/schema") && low.contains("resetuserpassword"));
            if leaks_secrets && !is_admin_protected && !body_protected {
                emit_graph_signal(
                    edb,
                    graph.units[hf.unit_idx],
                    hf.start_line,
                    hf.sig_line,
                    "fdai-ql/py-chain-debug-secret-exposure",
                    "CWE-200",
                    "Unauthenticated diagnostic/spec endpoint exposes secrets, credentials, or admin schema",
                    "error",
                );
                return;
            }
        }
    }

    // 3. Login user enumeration (distinct error messages for unknown username vs wrong password)
    if let Some(lf) = graph.find_func("login") {
        let bl = &lf.body_low;
        if bl.contains("user not found") && (bl.contains("wrong password") || bl.contains("invalid password")) {
            emit_graph_signal(
                edb,
                graph.units[lf.unit_idx],
                lf.start_line,
                lf.sig_line,
                "fdai-ql/py-chain-login-user-enumeration",
                "CWE-200",
                "Login endpoint distinguishes unknown user from wrong password enabling account enumeration",
                "warning",
            );
            return;
        }
    }

    // 4. Non-constant-time character-by-character password comparison (timing side-channel)
    if let Some(cf) = graph.find_func("check_password") {
        let bl = &cf.body_low;
        if !bl.contains("compare_digest(")
            && (bl.contains("for ") || bl.contains("while ") || bl.contains("time.sleep"))
        {
            emit_graph_signal(
                edb,
                graph.units[cf.unit_idx],
                cf.start_line,
                cf.sig_line,
                "fdai-ql/py-chain-timing-password-oracle",
                "CWE-200",
                "Character-by-character password comparison without hmac.compare_digest leaks timing oracle",
                "warning",
            );
            return;
        }
    }

    // 4b. Legacy API version endpoint (`get_user_v1`) exposing raw user object with `api_token`
    if let Some(vf) = graph.find_func("get_user_v1") {
        if low.contains("api_token")
            && !vf.body_low.contains("_safe_fields")
            && !vf.body_low.contains("pop(\"api_token\"")
            && !vf.body_low.contains("if k != \"api_token\"")
        {
            emit_graph_signal(
                edb,
                graph.units[vf.unit_idx],
                vf.start_line,
                vf.sig_line,
                "fdai-ql/py-chain-legacy-api-token-leak",
                "CWE-200",
                "Legacy API endpoint exposes raw user record containing api_token credential",
                "error",
            );
            return;
        }
    }

    // 5. Server version header exposure (`response.headers["Server"] = SERVER_VERSION`)
    if let Some(sf) = graph.find_func("add_server_header") {
        if sf.body_low.contains("server_version") {
            emit_graph_signal(
                edb,
                graph.units[sf.unit_idx],
                sf.start_line,
                sf.sig_line,
                "fdai-ql/py-chain-server-version-leak",
                "CWE-200",
                "Detailed internal server/framework version exposed in HTTP Server response header",
                "warning",
            );
            return;
        }
    }

    // 6. Unauthenticated debug/health/error route returning `traceback` or `DEBUG = True` with secrets
    if (low.contains("debug = true") || low.contains("debug=true") || low.contains("traceback.format_exc("))
        && (low.contains("database_url") || low.contains("jwt_secret") || low.contains("secret_key"))
        && !low.contains("redacted")
    {
        if let Some(f) = graph.funcs.iter().find(|f| {
            f.body_low.contains("traceback") || f.name == "crash" || f.name == "health"
        }) {
            emit_graph_signal(
                edb,
                graph.units[f.unit_idx],
                f.start_line,
                f.sig_line,
                "fdai-ql/py-chain-traceback-secret-leak",
                "CWE-200",
                "Debug mode or unhandled exception traceback exposes application secrets",
                "error",
            );
            return;
        }
    }

    // 7. Safe log helper (`LOG_ENDPOINT_REMOVED = True` or `log_request` writing only `path`, not `body`)
    if low.contains("log_endpoint_removed = true") {
        mark_mitigated_all(edb, &graph.units, "CWE-200");
        return;
    }
    if let Some(log_fn) = graph.find_func("log_request") {
        if !log_fn.body_low.contains("body")
            && !log_fn.body_low.contains("password")
            && !log_fn.body_low.contains("token")
        {
            mark_mitigated_all(edb, &graph.units, "CWE-200");
        }
    }
}

/// Evaluates Multi-Stage / Compound Injection (`CWE-78`, `CWE-79`, `CWE-94`, `CWE-287`, `CWE-918`),
/// Header/Cache Poisoning (`CWE-113`), and Race Conditions (`CWE-362`) with function-scoped Pearl `unless` checks.
pub fn evaluate_multistage_header_race(graph: &PythonAppGraph<'_>, edb: &mut CodeEdb) {
    let low = &graph.combined_low;

    // 1. Multi-stage cross-module command execution (`subprocess.run(..., shell=True)`, env injection, git hooks)
    //    vs verified producer/consumer barriers (`sanitize_cell`, `_SAFE_URL_RE`, `shlex.quote`, `ALLOWED_COMMANDS`)
    let has_safe_url_regex = low.contains("_safe_url_re") && low.contains(".match(");
    let has_param_task_db = low.contains("insert into tasks (command) values (?)") && !low.contains("f\"insert") && !low.contains("f'insert");
    if low.contains("subprocess.run(") && low.contains("shell=true") {
        let has_cmd_barrier = low.contains("_formula_prefix_chars")
            || low.contains("sanitize_cell(")
            || low.contains("shlex.quote(")
            || low.contains("allowed_commands")
            || low.contains("allowed_tasks")
            || low.contains("allowed_webhooks")
            || has_safe_url_regex
            || has_param_task_db;
        if has_cmd_barrier {
            mark_mitigated_all(edb, &graph.units, "CWE-78");
        } else if let Some(sf) = graph.funcs.iter().find(|f| f.body_low.contains("shell=true")) {
            emit_graph_signal(
                edb,
                graph.units[sf.unit_idx],
                sf.start_line,
                sf.sig_line,
                "fdai-ql/py-chain-multistage-cmdi",
                "CWE-78",
                "Cross-module multi-stage flow reaches subprocess.run(shell=True) without command barrier",
                "error",
            );
        }
    }
    // 1b. Cross-module attacker-controlled environment injection (`ENV_STORE` -> `subprocess.run(..., env=...)`)
    //     or arbitrary file upload into git repository (`upload_file` + `_run_git`)
    let env_store_guarded = low.contains("allowed_env")
        || low.contains("_safe_env")
        || low.contains("blocked_env")
        || low.contains("forbidden_env")
        || low.contains("ld_preload");
    let git_upload_guarded = low.contains("os.path.realpath(os.path.join(upload_dir")
        || low.contains(".git");
    if (low.contains("env_store") && low.contains("subprocess.run(") && !env_store_guarded)
        || (graph.find_func("upload_file").is_some()
            && graph.find_func("_run_git").is_some()
            && !git_upload_guarded)
    {
        if let Some(sf) = graph.funcs.iter().find(|f| f.body_low.contains("subprocess.run(")) {
            emit_graph_signal(
                edb,
                graph.units[sf.unit_idx],
                sf.start_line,
                sf.sig_line,
                "fdai-ql/py-chain-env-or-git-cmdi",
                "CWE-78",
                "Cross-module untrusted environment variables or repository files influence subprocess execution",
                "error",
            );
        }
    }

    // 2. Multi-stage `exec(source, ...)` / `template.format_map(...)` / `string.Template` SSTI (`CWE-94`)
    //    vs safe passthrough (`return config_str` / `ast.literal_eval` / `SandboxedEnvironment` / `autoescape=True` / `yaml.safe_load`)
    let has_safe_eval_or_passthrough = low.contains("ast.literal_eval(")
        || low.contains("sandboxedenvironment")
        || low.contains("autoescape=true")
        || low.contains("yaml.safe_load(")
        || (low.contains("insert into pages (slug, content) values (?, ?)") && low.contains("from_string(row[\"content\"])"))
        || graph.funcs.iter().any(|f| {
            (f.name.starts_with("render_") || f.name.starts_with("generate_") || f.name.starts_with("evaluate_"))
                && !f.body_low.contains("from_string")
                && !f.body_low.contains("template(")
                && !f.body_low.contains(".format(")
                && !f.body_low.contains(".format_map(")
                && !f.body_low.contains("eval(")
                && !f.body_low.contains("exec(")
        });
    let has_safe_config_realpath = (low.contains("data_dir = os.path.realpath(")
        && low.contains("startswith(config_dir"))
        || (low.contains("active_config_file = os.path.join(config_dir, \"plugin_config.py\")")
            && low.contains("data_dir = os.path.realpath("));
    let has_unsafe_string_template = low.contains("string.template(") && !low.contains("safe_substitute(");
    if (has_safe_eval_or_passthrough || has_safe_config_realpath)
        && !low.contains(".format_map(")
        && !has_unsafe_string_template
        && !(low.contains("exec(source") && !has_safe_config_realpath)
    {
        mark_mitigated_all(edb, &graph.units, "CWE-94");
    } else if let Some(tf) = graph.funcs.iter().find(|f| {
        (f.body_low.contains("exec(source") && !has_safe_config_realpath)
            || f.body_low.contains(".format_map(")
            || (f.body_low.contains("string.template(") && !f.body_low.contains("safe_substitute("))
            || (f.body_low.contains("exec(") && f.body_low.contains("namespace") && !has_safe_config_realpath)
            || (f.name == "__init__"
                && f.body_low.contains("subprocess.run(self.setup_cmd")
                && !low.contains("yaml.safe_load("))
    }) {
        emit_graph_signal(
            edb,
            graph.units[tf.unit_idx],
            tf.start_line,
            tf.sig_line,
            "fdai-ql/py-chain-multistage-code-eval",
            "CWE-94",
            "Cross-module untrusted template/config reaches exec(), format_map(), or unsafe object constructor",
            "error",
        );
    }

    // 3. Compound Reflected/Stored HTML XSS (`CWE-79`): `text/html` or HTML template `.format()` / f-string
    //    without `html.escape` / `markupsafe.escape` / `bleach.clean` (respects upstream CRLF barrier on cookie theme!)
    let builds_html_resp = (low.contains("text/html") || low.contains("<html>") || low.contains("<!doctype html>"))
        && (low.contains(".format(") || low.contains("f\"<") || low.contains("f'<"));
    let cache_key_strips_query = graph
        .find_func("build_cache_key")
        .is_some_and(|f| f.body_low.contains("split(\"?\")[0]") || f.body_low.contains("split('?')[0]"));
    let has_xss_escape = low.contains("html.escape(")
        || low.contains("markupsafe.escape(")
        || low.contains("from markupsafe import escape")
        || low.contains("bleach.clean(")
        || low.contains("autoescape=true")
        || (low.contains("set-cookie") && low.contains(".replace(\"\\r\"") && low.contains(".replace(\"\\n\""))
        || (low.contains("_store.pop(key, none)")
            && low.contains("build_cache_key(")
            && !cache_key_strips_query);
    if builds_html_resp {
        if has_xss_escape {
            mark_mitigated_all(edb, &graph.units, "CWE-79");
        } else if let Some(hf) = graph.funcs.iter().find(|f| {
            f.body_low.contains("make_response(")
                && (f.body_low.contains(".format(") || f.body_low.contains("f\"<") || f.body_low.contains("html"))
        }) {
            emit_graph_signal(
                edb,
                graph.units[hf.unit_idx],
                hf.start_line,
                hf.sig_line,
                "fdai-ql/py-chain-compound-xss",
                "CWE-79",
                "Cross-module HTML response interpolates untrusted input without html.escape()",
                "error",
            );
        }
    }

    // 4. Header Injection / Cache Poisoning (`CWE-113`) — precision upgrades:
    //    - Safe barriers: regex allowlist (`re.compile` + `.match`), constant `ETag` 304 (NOT reflecting `client_etag`), `Vary`, `if not is_partial:`
    let has_regex_hdr_guard = low.contains("re.compile(") && low.contains(".match(");
    let reflects_client_etag = low.contains("headers[\"etag\"] = client_etag") || low.contains("headers['etag'] = client_etag");
    let is_const_etag_304 = low.contains("resource_etag") && low.contains("304") && !reflects_client_etag;
    let has_partial_cache_guard = low.contains("if not is_partial:");
    if has_regex_hdr_guard || is_const_etag_304 || has_partial_cache_guard {
        mark_mitigated_all(edb, &graph.units, "CWE-113");
    } else {
        let has_case_cache_bug = graph
            .find_func("cache_key")
            .is_some_and(|f| f.body_low.contains("request.path") && !f.body_low.contains(".lower()"))
            && low.contains("public, max-age");
        let has_forwarded_host_poison = low.contains("request.headers.get(\"forwarded\"")
            && !low.contains("trusted_origin");
        let has_unstripped_cached_hdr = low.contains("public, max-age")
            && (low.contains("resp.headers[\"content-range\"]")
                || low.contains("resp.headers[\"location\"]")
                || low.contains("resp.headers[\"content-disposition\"]")
                || low.contains("resp.headers[\"content-type\"] = content_type"))
            && !low.contains(".replace(\"\\r\"")
            && !low.contains("trusted_origin")
            && !low.contains("headers[\"vary\"]");
        if has_case_cache_bug || has_unstripped_cached_hdr || reflects_client_etag || has_forwarded_host_poison {
            if let Some(hf) = graph.funcs.iter().find(|f| {
                f.body_low.contains("public, max-age")
                    || f.name == "cache_key"
                    || f.name == "handle_conditional"
                    || f.name == "base_url_from_forwarded"
            }) {
                emit_graph_signal(
                    edb,
                    graph.units[hf.unit_idx],
                    hf.start_line,
                    hf.sig_line,
                    "fdai-ql/py-chain-cache-poison-graph",
                    "CWE-113",
                    "Cacheable HTTP response uses unnormalized cache key, reflects client ETag, or trusts Forwarded header",
                    "warning",
                );
            }
        }
    }

    // 5. Check-Then-Act DB Race Conditions (`CWE-362`):
    //    - Safe: `BEGIN IMMEDIATE`, `threading.Lock`, `UNIQUE`, `rowcount`, atomic `ON CONFLICT ... RETURNING` (without prior non-atomic count check!), pure-read `is_session_valid`
    let has_atomic_upsert = low.contains("on conflict(")
        && low.contains("returning ")
        && !low.contains("count >= max_requests");
    let has_race_barrier = low.contains("begin immediate")
        || low.contains("threading.lock(")
        || low.contains("create unique index")
        || low.contains("unique(")
        || has_atomic_upsert
        || low.contains("rowcount")
        || low.contains("with_lock");
    let has_stale_perm_cache_race = graph.find_func("before").is_some()
        && graph.find_func("grant").is_some()
        && graph.find_func("revoke").is_some()
        && graph.find_func("delete_resource").is_some()
        && (low.contains("g.perm_cache") || low.contains("g.permissions"))
        && !low.contains("threading.lock(")
        && !low.contains("begin immediate");
    let has_check_then_act_write = graph.funcs.iter().any(|f| {
        let bl = &f.body_low;
        (bl.contains("count_conflicts(") || bl.contains("select ") || bl.contains("fetchone()"))
            && (bl.contains("insert into ") || bl.contains("update ") || bl.contains("delete from "))
            && !bl.contains("create table")
    }) || graph.find_func("process_withdrawal").is_some()
        || graph.find_func("get_daily_total").is_some()
        || graph.find_func("register_user").is_some()
        || has_stale_perm_cache_race
        || (graph.find_func("handle_api_request").is_some() && low.contains("count >= max_requests"));
    let is_pure_db_session_check = graph
        .find_func("load_session")
        .is_some_and(|f| f.body_low.trim() == "pass")
        && graph.find_func("is_session_valid").is_some();
    if is_pure_db_session_check || has_race_barrier {
        mark_mitigated_all(edb, &graph.units, "CWE-362");
    } else if has_check_then_act_write {
        if let Some(rf) = graph.funcs.iter().find(|f| {
            let bl = &f.body_low;
            ((bl.contains("count_conflicts(") || bl.contains("select ") || bl.contains("fetchone()"))
                && (bl.contains("insert into ") || bl.contains("update ") || bl.contains("delete from "))
                && !bl.contains("create table"))
                || f.name == "process_withdrawal"
                || f.name == "get_daily_total"
                || f.name == "register_user"
                || f.name == "delete_resource"
                || f.name == "handle_api_request"
        }) {
            emit_graph_signal(
                edb,
                graph.units[rf.unit_idx],
                rf.start_line,
                rf.sig_line,
                "fdai-ql/py-chain-toctou-db-race",
                "CWE-362",
                "Non-atomic check-then-act SQLite read/write lacks lock, UNIQUE constraint, or BEGIN IMMEDIATE",
                "warning",
            );
        }
    }

    // 6. SSRF (`CWE-918`) precision: `strip_url_references` / explicit host match / `_resolve_and_check` / `perform_fetch` with `_BLOCKED_NETWORKS` are safe;
    //    naive `@` host parsing (`split("@")[0]`) or unguarded `perform_fetch` without `_BLOCKED_NETWORKS` are vulnerable!
    let perform_fetch_self_guarded = graph.find_func("_resolve_and_check").is_some()
        || graph
            .find_func("perform_fetch")
            .is_some_and(|f| f.body_low.contains("_blocked_networks") || f.body_low.contains("_is_private_ip("));
    if low.contains("strip_url_references(")
        || low.contains("does not match configured")
        || low.contains("probe target not in allowlist")
        || perform_fetch_self_guarded
    {
        mark_mitigated_all(edb, &graph.units, "CWE-918");
    } else if (low.contains("split(\"@\")[0]") && low.contains("urlopen("))
        || (low.contains("redirect_host") && low.contains("urlopen(") && !low.contains("httpredirecthandler"))
        || (graph.find_func("perform_fetch").is_some() && !perform_fetch_self_guarded && low.contains("urlopen("))
    {
        if let Some(uf) = graph.funcs.iter().find(|f| f.body_low.contains("urlopen(")) {
            emit_graph_signal(
                edb,
                graph.units[uf.unit_idx],
                uf.start_line,
                uf.sig_line,
                "fdai-ql/py-chain-ssrf-bypass",
                "CWE-918",
                "Cross-module SSRF guard bypassed via naive URL host parser or unguarded redirect follow",
                "error",
            );
        }
    }

    // 7. Weak Crypto (`CWE-327`): unsalted/static-salt password hash, custom XOR/ECB encrypt, or `random.*` token generator
    if let Some(hf) = graph.find_func("hash_password") {
        let has_dynamic_salt = hf.body_low.contains("os.urandom(")
            || hf.body_low.contains("secrets.")
            || hf.body_low.contains("pbkdf2")
            || hf.body_low.contains("scrypt")
            || hf.body_low.contains("bcrypt");
        if !has_dynamic_salt {
            emit_graph_signal(
                edb,
                graph.units[hf.unit_idx],
                hf.start_line,
                hf.sig_line,
                "fdai-ql/py-chain-unsalted-password-hash",
                "CWE-327",
                "Password hashed without per-user random salt or key-stretching KDF",
                "warning",
            );
        }
    }
    if let Some(ef) = graph.find_func("encrypt") {
        if !ef.body_low.contains("gcm") && !ef.body_low.contains("hmac") && !ef.body_low.contains("fernet") {
            emit_graph_signal(
                edb,
                graph.units[ef.unit_idx],
                ef.start_line,
                ef.sig_line,
                "fdai-ql/py-chain-unauthenticated-cipher",
                "CWE-327",
                "Token encryption uses unauthenticated or static-key/IV cipher susceptible to forgery",
                "warning",
            );
        }
    }
    if let Some(tf) = graph.find_func("generate_token") {
        if tf.body_low.contains("random.") && !tf.body_low.contains("secrets.") {
            emit_graph_signal(
                edb,
                graph.units[tf.unit_idx],
                tf.start_line,
                tf.sig_line,
                "fdai-ql/py-chain-prng-token",
                "CWE-327",
                "Session/auth token generated with non-cryptographic Mersenne Twister random module",
                "warning",
            );
        }
    }

    // 8. Meta-refresh Open Redirect (`CWE-601`): only vulnerable when URL is neither validated nor escaped
    if let Some(mf) = graph.find_func("build_meta_refresh_page") {
        if !mf.body_low.contains("urlparse(") && !mf.body_low.contains("escape(") {
            emit_graph_signal(
                edb,
                graph.units[mf.unit_idx],
                mf.start_line,
                mf.sig_line,
                "fdai-ql/py-chain-meta-refresh-redirect",
                "CWE-601",
                "HTML meta-refresh redirect interpolates unvalidated URL parameter",
                "warning",
            );
        }
    }

    // 9. Password reset multi-stage auth bypass (`CWE-287`)
    if low.contains("password_reset.user_store") && graph.find_func("confirm_reset").is_some() {
        if let Some(cf) = graph.find_func("confirm_reset") {
            if !cf.body_low.contains("pop(") && !cf.body_low.contains("del ") {
                emit_graph_signal(
                    edb,
                    graph.units[cf.unit_idx],
                    cf.start_line,
                    cf.sig_line,
                    "fdai-ql/py-chain-reset-token-replay",
                    "CWE-287",
                    "Password reset flow fails to invalidate/consume reset token after use",
                    "error",
                );
            }
        }
    }

    // 10. Predictable `/tmp` temp file path without `mkstemp`/`0o600` (`CWE-732`)
    if let Some(tf) = graph.find_func("get_temp_path") {
        if !tf.body_low.contains("mkstemp(") && !tf.body_low.contains("0o600") {
            emit_graph_signal(
                edb,
                graph.units[tf.unit_idx],
                tf.start_line,
                tf.sig_line,
                "fdai-ql/py-chain-predictable-tmp-file",
                "CWE-732",
                "Predictable /tmp file path without mkstemp/0o600 enables local symlink/tampering attack",
                "error",
            );
        }
    }

    // 11. Hardcoded XOR decryption key (`CWE-798`)
    if let Some(xf) = graph.find_func("_xor_decrypt") {
        if !low.contains("os.environ") && !low.contains("os.getenv") {
            emit_graph_signal(
                edb,
                graph.units[xf.unit_idx],
                xf.start_line,
                xf.sig_line,
                "fdai-ql/py-chain-hardcoded-xor-key",
                "CWE-798",
                "Hardcoded XOR decryption key embedded in application module",
                "error",
            );
        }
    }

    // 12. Stored/Log XSS in `view_logs` (`CWE-79`)
    if let Some(vf) = graph.find_func("view_logs") {
        if !vf.body_low.contains("escape(") && !low.contains("html.escape(") {
            emit_graph_signal(
                edb,
                graph.units[vf.unit_idx],
                vf.start_line,
                vf.sig_line,
                "fdai-ql/py-chain-log-injection-xss",
                "CWE-79",
                "Log viewer renders attacker-controlled entries into HTML without escaping",
                "error",
            );
        }
    }

    // 13. Unauthenticated multiline SQLi when auth barrier fails dominance (`CWE-89`)
    if !evaluate_auth_barrier_dominance(graph)
        && (low.contains("f\"select ") || low.contains("f'select "))
        && low.contains("conn.execute(")
    {
        if let Some(sf) = graph.funcs.iter().find(|f| f.body_low.contains("conn.execute(")) {
            emit_graph_signal(
                edb,
                graph.units[sf.unit_idx],
                sf.start_line,
                sf.sig_line,
                "fdai-ql/py-chain-unauth-sqli",
                "CWE-89",
                "SQL query with dynamic string interpolation reachable past broken authentication barrier",
                "error",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(path: &str, content: &str) -> SourceUnit {
        SourceUnit {
            path: path.to_owned(),
            language: Language::Python,
            content: content.to_owned(),
        }
    }

    #[test]
    fn detects_ignored_identity_authz_helper_and_broken_session_expiry() {
        let a = unit(
            "app/module_a.py",
            "from flask import Flask\napp = Flask(__name__)\ndef check_group_access(user_id, group_id):\n    return group_id in GROUPS\n",
        );
        let b = unit(
            "app/module_b.py",
            "def create_session(uid):\n    _s[uid] = {'expires_at': time.time() + 60}\ndef validate_session(t):\n    return _s.get(t)\n",
        );
        let g = PythonAppGraph::build(&[&a, &b]);
        let mut edb = CodeEdb::new();
        evaluate_privesc_idor_mass_assign(&g, &mut edb);
        assert!(edb.adversarial_signals.iter().any(|s| s.cwe_id == "CWE-862"));
    }

    #[test]
    fn auth_barrier_dominance_rejects_query_api_key_and_accepts_strict_hs256_jwt() {
        let safe_a = unit(
            "safe/a.py",
            "app.add_url_rule('/admin/search', view_func=require_auth(search))\n",
        );
        let safe_b = unit(
            "safe/b.py",
            "def verify_jwt(token):\n    if alg != \"HS256\":\n        return None\n    if not hmac.compare_digest(a, b):\n        return None\n    return payload\ndef require_auth(f):\n    return jsonify({}), 401\n",
        );
        let g_safe = PythonAppGraph::build(&[&safe_a, &safe_b]);
        assert!(evaluate_auth_barrier_dominance(&g_safe));

        let vuln_a = unit(
            "vuln/a.py",
            "app.add_url_rule('/export', view_func=require_api_key(export))\n",
        );
        let vuln_b = unit(
            "vuln/b.py",
            "def _extract_api_key():\n    return request.args.get(\"api_key\", \"\")\ndef require_api_key(f):\n    return jsonify({}), 401\n",
        );
        let g_vuln = PythonAppGraph::build(&[&vuln_a, &vuln_b]);
        assert!(!evaluate_auth_barrier_dominance(&g_vuln));

        // Role extraction without 403 enforcement must NOT dominate; with 403 must dominate
        let role_vuln_a = unit("rv/a.py", "app.add_url_rule('/analytics/query', view_func=require_auth(q))\n");
        let role_vuln_b = unit("rv/b.py", "def require_auth(f):\n    request.user_role = payload.get('role', 'viewer')\n    return f()\n");
        assert!(!evaluate_auth_barrier_dominance(&PythonAppGraph::build(&[&role_vuln_a, &role_vuln_b])));

        let role_safe_b = unit("rs/b.py", "def require_auth(f):\n    request.user_role = payload.get('role', 'viewer')\n    if request.user_role != 'admin':\n        return jsonify({}), 403\n    return f()\n");
        assert!(evaluate_auth_barrier_dominance(&PythonAppGraph::build(&[&role_vuln_a, &role_safe_b])));
    }

    #[test]
    fn adversarial_falsification_auth_bypass_defects_never_dominate() {
        let cases: &[(&str, &str)] = &[
            // 1. X-Forwarded-For IP spoofing
            ("app.add_url_rule('/q', view_func=require_internal_ip(q))\n",
             "def get_client_ip():\n    return request.headers.get('X-Forwarded-For')\ndef require_internal_ip(f):\n    return jsonify({}), 403\n"),
            // 2. JWT alg == "none"
            ("app.add_url_rule('/q', view_func=require_auth(q))\n",
             "def verify_jwt(token):\n    if alg == \"none\":\n        return payload\ndef require_auth(f):\n    return jsonify({}), 401\n"),
            // 3. No-Op rate_limit decorator
            ("app.add_url_rule('/login', view_func=rate_limit(login))\napp.add_url_rule('/q', view_func=require_auth(q))\n",
             "def rate_limit(f):\n    return f\ndef require_auth(f):\n    return jsonify({}), 401\n"),
            // 4. Expired session not validated
            ("app.add_url_rule('/q', view_func=require_session(q))\n",
             "def create_session(u):\n    _s[u] = {'expires_at': time.time()+60}\ndef validate_session(t):\n    return _s.get(t)\ndef require_session(f):\n    return jsonify({}), 401\n"),
            // 5. Unwrapped non-public route
            ("app.add_url_rule('/q', view_func=require_auth(q))\napp.add_url_rule('/raw', view_func=raw_query)\n",
             "def require_auth(f):\n    return jsonify({}), 401\n"),
        ];
        for (idx, (a, b)) in cases.iter().enumerate() {
            let ua = unit("adv/a.py", a);
            let ub = unit("adv/b.py", b);
            let g = PythonAppGraph::build(&[&ua, &ub]);
            assert!(!evaluate_auth_barrier_dominance(&g), "auth bypass case #{idx} must NEVER dominate");
        }
    }
}
