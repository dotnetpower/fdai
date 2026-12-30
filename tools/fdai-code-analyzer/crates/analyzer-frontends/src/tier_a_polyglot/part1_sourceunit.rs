// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_sourceunit` split from `tier_a_polyglot`.

#[allow(unused_imports)]
use super::*;


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceUnit {
    pub path: String,
    pub content: String,
    pub language: Language,
}

impl SourceUnit {
    #[must_use]
    pub fn from_path_and_content(path: impl Into<String>, content: impl Into<String>) -> Option<Self> {
        let path_str = path.into();
        let language = Language::from_path(&path_str)?;
        Some(Self {
            path: path_str,
            content: content.into(),
            language,
        })
    }
}

#[derive(Clone, Debug)]
pub(super) struct PendingCall {
    pub(super) call_node_id: u32,
    pub(super) call_site_id: u32,
    pub(super) callee_name: String,
    pub(super) arg_nodes: Vec<u32>,
    pub(super) lhs_node: Option<u32>,
    pub(super) enclosing_fn: u32,
}

pub(super) fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(super) fn extract_identifiers(expr: &str) -> Vec<String> {
    let bytes = expr.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && is_ident_char(bytes[i]) {
                i += 1;
            }
            if let Ok(tok) = std::str::from_utf8(&bytes[start..i]) {
                if !is_keyword(tok) {
                    out.push(tok.to_owned());
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

pub(super) fn is_keyword(tok: &str) -> bool {
    matches!(
        tok,
        "fn" | "def"
            | "function"
            | "async"
            | "await"
            | "pub"
            | "let"
            | "mut"
            | "const"
            | "var"
            | "return"
            | "if"
            | "else"
            | "elif"
            | "for"
            | "while"
            | "match"
            | "switch"
            | "case"
            | "try"
            | "catch"
            | "except"
            | "finally"
            | "public"
            | "private"
            | "protected"
            | "static"
            | "void"
            | "class"
            | "struct"
            | "impl"
            | "import"
            | "from"
            | "export"
            | "func"
            | "package"
            | "true"
            | "false"
            | "null"
            | "None"
            | "nil"
            | "int"
            | "str"
            | "string"
            | "String"
            | "bool"
            | "boolean"
            | "char"
            | "auto"
            | "new"
            | "this"
            | "self"
            | "in"
            | "and"
            | "or"
            | "not"
    )
}

pub(super) fn strip_line_comment(line: &str, lang: Language) -> &str {
    let marker = match lang {
        Language::Python | Language::IaCWorkflow => "#",
        _ => "//",
    };
    let bytes = line.as_bytes();
    let m_bytes = marker.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && (in_single || in_double) {
            i += 2;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
        } else if b == b'"' && !in_single {
            in_double = !in_double;
        } else if !in_single && !in_double && bytes[i..].starts_with(m_bytes) {
            return line.get(..i).unwrap_or(line);
        }
        i += 1;
    }
    line
}

pub(super) fn parse_fn_signature(trimmed: &str, lang: Language) -> Option<(String, Vec<String>)> {
    let header = match lang {
        Language::Python => trimmed
            .strip_prefix("async def ")
            .or_else(|| trimmed.strip_prefix("def "))?,
        Language::Rust => {
            let s = trimmed
                .trim_start_matches("pub(crate) ")
                .trim_start_matches("pub ")
                .trim_start_matches("async ");
            s.strip_prefix("fn ")?
        }
        Language::TypeScript => {
            let s = trimmed
                .trim_start_matches("export ")
                .trim_start_matches("default ")
                .trim_start_matches("async ");
            if let Some(rest) = s.strip_prefix("function ") {
                rest
            } else if trimmed.contains("=>") && trimmed.contains('(') && trimmed.contains('=') {
                // const foo = (a, b) => ...
                let eq = trimmed.find('=')?;
                let lhs = trimmed[..eq]
                    .trim()
                    .trim_start_matches("export ")
                    .trim_start_matches("const ")
                    .trim_start_matches("let ")
                    .trim_start_matches("var ")
                    .trim();
                let rhs = trimmed[eq + 1..].trim().trim_start_matches("async ");
                let lp = rhs.find('(')?;
                let rp = rhs.get(lp + 1..)?.find(')')?;
                let params = split_params(rhs.get(lp + 1..lp + 1 + rp)?);
                if lhs.is_empty() || !lhs.bytes().all(is_ident_char) {
                    return None;
                }
                return Some((lhs.to_owned(), params));
            } else {
                return None;
            }
        }
        Language::Go => {
            let rest = trimmed.strip_prefix("func ")?.trim_start();
            // Skip method receiver `func (s *Srv) Handle(...)`
            if rest.starts_with('(') {
                let close = rest.find(')')?;
                rest[close + 1..].trim_start()
            } else {
                rest
            }
        }
        Language::Java | Language::CSharp | Language::CCpp => {
            if trimmed.starts_with("if")
                || trimmed.starts_with("for")
                || trimmed.starts_with("while")
                || trimmed.starts_with("switch")
                || trimmed.starts_with("catch")
                || trimmed.starts_with("return")
                || trimmed.contains('=')
                || !trimmed.contains('(')
                || !trimmed.contains(')')
            {
                return None;
            }
            if !(trimmed.ends_with('{') || trimmed.ends_with(')')) {
                return None;
            }
            let lp = trimmed.find('(')?;
            let before = trimmed[..lp].trim();
            let name = before.split_whitespace().last()?.trim_start_matches('*');
            if name.is_empty() || is_keyword(name) || !name.bytes().all(is_ident_char) {
                return None;
            }
            let rp = trimmed[lp + 1..].find(')')?;
            let params = split_params(&trimmed[lp + 1..lp + 1 + rp]);
            return Some((name.to_owned(), params));
        }
        Language::Kotlin
        | Language::Php
        | Language::Ruby
        | Language::Swift
        | Language::IaCWorkflow => return None,
    };

    let lp = header.find('(')?;
    let name = header[..lp]
        .trim()
        .split('<')
        .next()
        .unwrap_or("")
        .trim();
    if name.is_empty() || !name.bytes().all(is_ident_char) {
        return None;
    }
    let rp = header[lp + 1..].find(')')?;
    let params = split_params(&header[lp + 1..lp + 1 + rp]);
    Some((name.to_owned(), params))
}

pub(super) fn split_params(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        // Strip default value (`x = 1`), Rust/TS/Py type (`x: str`), or C/Java/C#/Go type (`String x` / `x string`).
        let no_def = p.split('=').next().unwrap_or(p).trim();
        let no_colon = no_def.split(':').next().unwrap_or(no_def).trim();
        let cleaned = no_colon
            .trim_start_matches("mut ")
            .trim_start_matches('&')
            .trim_start_matches('*')
            .trim();
        // If two whitespace-separated tokens remain, distinguish `Type name` (C/Java/C#) vs `name Type` (Go).
        let tokens: Vec<&str> = cleaned.split_whitespace().collect();
        let candidate = if tokens.len() >= 2 {
            // In Go `r *http.Request`, first token is identifier name; in Java/C# `HttpRequest req`, last token is name.
            let last = tokens[tokens.len() - 1].trim_start_matches('*');
            let first = tokens[0].trim_start_matches('*');
            if last.contains('.') || last.contains('[') || last.starts_with('*') {
                first
            } else {
                last
            }
        } else {
            tokens.first().copied().unwrap_or("")
        };
        if !candidate.is_empty()
            && candidate != "self"
            && candidate != "this"
            && candidate.bytes().all(is_ident_char)
        {
            out.push(candidate.to_owned());
        }
    }
    out
}

pub(super) fn is_route_annotation(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("@app.route")
        || l.contains("@app.get")
        || l.contains("@app.post")
        || l.contains("@router.")
        || l.contains("@getmapping")
        || l.contains("@postmapping")
        || l.contains("@requestmapping")
        || l.contains("[httpget")
        || l.contains("[httppost")
        || l.contains("#[get(")
        || l.contains("#[post(")
        || l.contains("app.get(")
        || l.contains("app.post(")
        || l.contains("router.get(")
        || l.contains("router.post(")
        || l.contains("http.handlefunc")
}

pub(super) fn is_auth_guard_line(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("require_auth")
        || l.contains("authorize")
        || l.contains("check_permission")
        || l.contains("is_authenticated")
        || l.contains("verify_jwt")
        || l.contains("@login_required")
        || l.contains("[authorize]")
        || l.contains("preauthorize")
}

/// Detects context-specific sanitizer invocations so SQL binding only sanitizes `sql`,
/// HTML escaping only sanitizes `xss`, path canonicalization only sanitizes `path`, etc.
pub(super) fn detect_sanitizer_domains(expr: &str) -> Vec<&'static str> {
    let l = expr.to_ascii_lowercase();
    let mut domains = Vec::new();
    // Parameterized SQL binding / prepared statements
    if l.contains("preparestatement")
        || l.contains("setstring(")
        || l.contains("sqlx::query!")
        || l.contains("bind(")
        || l.contains("parameters.addwithvalue")
        || (l.contains("execute(") && (l.contains(", (") || l.contains(", [") || l.contains("?,") || l.contains("$1")))
        || l.contains("sql_escape")
    {
        domains.push("sql");
    }
    if l.contains("escape_html")
        || l.contains("html.escape")
        || l.contains("dompurify.sanitize")
        || l.contains("encodeforhtml")
        || l.contains("htmlencode")
    {
        domains.push("xss");
    }
    if l.contains("shlex.quote")
        || l.contains("escapeshellarg")
        || l.contains("command::new(") && !l.contains("\"-c\"") && !l.contains("\"/c\"")
    {
        domains.push("cmd");
    }
    if l.contains("canonicalize(")
        || l.contains("os.path.realpath")
        || l.contains("path.normalize")
        || l.contains("filepath.clean")
        || l.contains("starts_with(base")
        || l.contains("startswith(base")
    {
        domains.push("path");
    }
    if l.contains("allowlist")
        || l.contains("validate_url")
        || l.contains("is_safe_url")
        || l.contains("reject_private_ip")
    {
        domains.push("ssrf");
    }
    if l.contains("int(")
        || l.contains("parse::<i64>")
        || l.contains("parse::<u64>")
        || l.contains("integer.parseint")
        || l.contains("strconv.atoi")
    {
        domains.push("sql");
        domains.push("cmd");
        domains.push("path");
    }
    domains
}

/// Parses an assignment `lhs = rhs` (excluding `==`, `!=`, `<=`, `>=`, `=>`).
pub(super) fn split_assignment(stmt: &str) -> Option<(&str, &str)> {
    let bytes = stmt.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut paren_depth = 0_i32;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && (in_single || in_double) {
            i += 2;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
        } else if b == b'"' && !in_single {
            in_double = !in_double;
        } else if !in_single && !in_double {
            if b == b'(' {
                paren_depth += 1;
            } else if b == b')' {
                paren_depth -= 1;
            } else if b == b'=' && paren_depth == 0 {
                let prev = if i > 0 { bytes[i - 1] } else { 0 };
                let next = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
                if prev != b'!' && prev != b'<' && prev != b'>' && prev != b'=' && next != b'=' && next != b'>' {
                    let lhs = stmt[..i].trim().trim_end_matches(':');
                    let rhs = stmt[i + 1..].trim();
                    return Some((lhs, rhs));
                }
            }
        }
        i += 1;
    }
    None
}

/// Extracts simple call `callee(arg1, arg2, ...)` from an expression.
pub(super) fn parse_call_expr(expr: &str) -> Option<(String, Vec<String>)> {
    let lp = expr.find('(')?;
    let rp = expr.rfind(')')?;
    if rp <= lp {
        return None;
    }
    let before = expr[..lp].trim();
    // Handle `await foo(...)`, `return foo(...)`, `new Foo(...)`
    let callee_part = before
        .split_whitespace()
        .last()?
        .trim_start_matches('&')
        .trim_start_matches('*');
    if callee_part.is_empty()
        || is_keyword(callee_part)
        || !callee_part
            .bytes()
            .all(|b| is_ident_char(b) || b == b'.' || b == b':')
    {
        return None;
    }
    let args_raw = &expr[lp + 1..rp];
    let mut args = Vec::new();
    let mut current = String::new();
    let mut depth = 0_i32;
    let mut in_s = false;
    let mut in_d = false;
    for ch in args_raw.chars() {
        match ch {
            '\'' if !in_d => {
                in_s = !in_s;
                current.push(ch);
            }
            '"' if !in_s => {
                in_d = !in_d;
                current.push(ch);
            }
            '(' | '[' | '{' if !in_s && !in_d => {
                depth += 1;
                current.push(ch);
            }
            ')' | ']' | '}' if !in_s && !in_d => {
                depth -= 1;
                current.push(ch);
            }
            ',' if depth == 0 && !in_s && !in_d => {
                let t = current.trim();
                if !t.is_empty() {
                    args.push(t.to_owned());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        args.push(current.trim().to_owned());
    }
    Some((callee_part.to_owned(), args))
}

pub(super) fn parse_simple_int_literal(expr: &str) -> Option<i64> {
    let t = expr.trim().trim_end_matches(';');
    t.parse::<i64>().ok()
}

pub(super) fn extract_if_guard(trimmed: &str) -> Option<String> {
    let rest = trimmed
        .strip_prefix("if ")
        .or_else(|| trimmed.strip_prefix("elif "))
        .or_else(|| trimmed.strip_prefix("if("))?;
    let cond = rest
        .trim_end_matches('{')
        .trim_end_matches(':')
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim();
    (!cond.is_empty()).then(|| cond.to_owned())
}

pub(super) fn extract_workflow_yaml(unit: &SourceUnit, file_id: SymId, edb: &mut CodeEdb, script_entry_nodes: &BTreeMap<String, u32>) {
    let fn_span = SourceSpan {
        file_id,
        start_line: 1,
        start_col: 1,
        end_line: u32::try_from(unit.content.lines().count().max(1)).unwrap_or(1),
        end_col: 1,
    };
    let wf_fn = edb.add_node(
        NodeKind::Function,
        Language::IaCWorkflow,
        &unit.path,
        &format!("workflow::{}", unit.path),
        "Workflow",
        0,
        fn_span,
        &unit.path,
    );

    let has_pull_request_target = unit
        .content
        .lines()
        .any(|l| {
            let t = l.trim();
            !t.starts_with('#') && t.contains("pull_request_target")
        });

    let mut env_vars: BTreeMap<String, u32> = BTreeMap::new();
    for (idx, raw_line) in unit.content.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(1);
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let span = SourceSpan {
            file_id,
            start_line: line_no,
            start_col: 1,
            end_line: line_no,
            end_col: u32::try_from(raw_line.len().max(1)).unwrap_or(1),
        };

        // GitHub Actions Supply Chain: unpinned third-party action (`uses: owner/repo@tag`, CWE-829)
        if let Some(uses_val) = trimmed
            .strip_prefix("- uses:")
            .or_else(|| trimmed.strip_prefix("uses:"))
            .map(str::trim)
        {
            let spec = uses_val
                .split('#')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches(['"', '\'']);
            if !spec.starts_with("./")
                && !spec.starts_with("docker://")
                && spec.contains('/')
            {
                let pinned_sha = spec
                    .rsplit_once('@')
                    .map(|(_, r)| r.trim())
                    .is_some_and(|r| {
                        r.len() == 40 && r.bytes().all(|b| b.is_ascii_hexdigit())
                    });
                if !pinned_sha {
                    let _ = edb.add_node(
                        NodeKind::IacResource,
                        Language::IaCWorkflow,
                        "gha.unpinned_action",
                        &format!("{}::L{line_no}::unpinned", unit.path),
                        "GhaSupplyChain",
                        wf_fn,
                        span,
                        trimmed,
                    );
                }
            }
        }

        // GitHub Actions Pwn Request: `pull_request_target` + checking out untrusted PR head ref (CWE-94)
        if has_pull_request_target
            && (trimmed.contains("github.event.pull_request.head.sha")
                || trimmed.contains("github.event.pull_request.head.ref")
                || trimmed.contains("github.head_ref"))
            && (trimmed.starts_with("ref:") || trimmed.contains("ref:"))
        {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "gha.pwn_request",
                &format!("{}::L{line_no}::pwn_request", unit.path),
                "GhaPwnRequest",
                wf_fn,
                span,
                trimmed,
            );
        }

        // GitHub Actions excessive token permission (`permissions: write-all`, CWE-250)
        if trimmed.replace(' ', "").eq_ignore_ascii_case("permissions:write-all") {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "gha.permissions_write_all",
                &format!("{}::L{line_no}::write_all", unit.path),
                "GhaOverprivileged",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Wave-11 IaC: Kubernetes Host Namespace / HostPath Escape (CWE-250)
        let compact_t = trimmed.replace(' ', "").to_ascii_lowercase();
        if compact_t.contains("hostnetwork:true")
            || compact_t.contains("hostpid:true")
            || compact_t.contains("hostipc:true")
            || compact_t.starts_with("hostpath:")
        {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "k8s.host_namespace_escape",
                &format!("{}::L{line_no}::k8s_host", unit.path),
                "K8sHostEscape",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Wave-11 IaC: Kubernetes RBAC Wildcard verbs/resources (`verbs: ["*"]`, CWE-284)
        if compact_t.contains("verbs:[\"*\"]")
            || compact_t.contains("verbs:['*']")
            || compact_t.contains("resources:[\"*\"]")
            || compact_t.contains("resources:['*']")
        {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "k8s.rbac_wildcard",
                &format!("{}::L{line_no}::k8s_rbac", unit.path),
                "K8sRbacWildcard",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Wave-11 IaC: Azure / Terraform Weak TLS (`TLS1_0`, `TLS1_1`, CWE-319)
        if compact_t.contains("min_tls_version=\"tls1_0\"")
            || compact_t.contains("min_tls_version=\"tls1_1\"")
            || compact_t.contains("minimumtlsversion:'tls1_0'")
            || compact_t.contains("minimumtlsversion:'tls1_1'")
        {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "iac.weak_tls_version",
                &format!("{}::L{line_no}::weak_tls", unit.path),
                "IacWeakTls",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Wave-11 IaC: Azure / Terraform Public Blob Storage or Key Vault Purge Protection Off (CWE-284)
        if compact_t.contains("allow_blob_public_access=true")
            || compact_t.contains("allow_nested_items_to_be_public=true")
            || compact_t.contains("purge_protection_enabled=false")
            || compact_t.contains("public_network_access_enabled=true")
        {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "iac.azure_public_or_unprotected_data",
                &format!("{}::L{line_no}::azure_data", unit.path),
                "IacAzureDataExposure",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Wave-11 IaC: Dockerfile unpinned `:latest` or insecure `curl | sh` (CWE-829 / CWE-494)
        let trim_low = trimmed.to_ascii_lowercase();
        if (trim_low.starts_with("from ") && trim_low.contains(":latest"))
            || (trim_low.contains("curl ") && (trim_low.contains("| sh") || trim_low.contains("| bash")))
        {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "dockerfile.unpinned_or_pipe_shell",
                &format!("{}::L{line_no}::dockerfile", unit.path),
                "DockerfileSupplyChain",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Wave-12 IaC: Emit compact IacResource node for CIS K8s, Azure TF/Bicep, Docker & GHA lines
        let is_wave12_iac = trim_low.contains("sys_admin")
            || trim_low.contains("net_admin")
            || trim_low.contains("sys_ptrace")
            || trim_low.contains("sys_module")
            || trim_low.contains("dac_override")
            || compact_t.contains("add:[\"all\"]")
            || compact_t.contains("add:[all]")
            || compact_t.contains("runasuser:0")
            || compact_t.contains("runasnonroot:false")
            || compact_t.contains("readonlyrootfilesystem:false")
            || compact_t.contains("type:unconfined")
            || compact_t.contains("privileged:true")
            || compact_t.contains("allowprivilegeescalation:true")
            || compact_t.contains("automountserviceaccounttoken:true")
            || compact_t.contains("name:cluster-admin")
            || trim_low.starts_with("image:")
            || trim_low.starts_with("- image:")
            || trim_low.contains("value:")
            || compact_t.contains("https_traffic_only_enabled=false")
            || compact_t.contains("enable_https_traffic_only=false")
            || compact_t.contains("supportshttpstrafficonly:false")
            || compact_t.contains("https_only=false")
            || compact_t.contains("255.255.255.255")
            || trim_low.contains("0.0.0.0/0")
            || compact_t.contains("local_account_disabled=false")
            || compact_t.contains("role_based_access_control_enabled=false")
            || compact_t.contains("disablelocalaccounts:false")
            || compact_t.contains("enable_rbac_authorization=false")
            || compact_t.contains("enablerbacauthorization:false")
            || compact_t.contains("soft_delete_retention_days=0")
            || compact_t.contains("allallowed")
            || compact_t.contains("destination_port_range=")
            || compact_t.contains("destinationportrange:")
            || compact_t.contains("admin_enabled=true")
            || compact_t.contains("adminuserenabled:true")
            || trim_low.contains("secrets.")
            || trim_low.contains("workflow_run")
            || compact_t.contains("self-hosted")
            || trim_low.contains("/var/run/docker.sock")
            || trim_low.starts_with("expose 2375")
            || compact_t == "healthchecknone"
            || compact_t == "userroot";
        if is_wave12_iac {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "iac.wave12_directive",
                &format!("{}::L{line_no}::wave12_iac", unit.path),
                "CloudIacDirective",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Wave-13 IaC: Emit compact IacResource node for Multi-Cloud (AWS/GCP/Istio/ArgoCD/Helm) & Multi-CI Supply-Chain lines
        let is_wave13_iac = compact_t.contains("public-read")
            || compact_t.contains("publicread")
            || compact_t.contains("block_public_acls=false")
            || compact_t.contains("ignore_public_acls=false")
            || compact_t.contains("\"action\":\"*\"")
            || compact_t.contains("actions=[\"*\"]")
            || compact_t.contains("from_port=22")
            || compact_t.contains("from_port=3389")
            || compact_t.contains("to_port=22")
            || compact_t.contains("to_port=3389")
            || compact_t.contains("publicly_accessible=true")
            || compact_t.contains("storage_encrypted=false")
            || compact_t.contains("storageencrypted:false")
            || compact_t.contains("http_tokens=")
            || compact_t.contains("httptokens:")
            || compact_t.contains("enable_key_rotation=false")
            || compact_t.contains("enablekeyrotation:false")
            || compact_t.contains("enable_logging=false")
            || compact_t.contains("is_multi_region_trail=false")
            || compact_t.contains("enable_log_file_validation=false")
            || compact_t.contains("encrypted=false")
            || trim_low.contains("allusers")
            || trim_low.contains("allauthenticatedusers")
            || compact_t.contains("enable_legacy_abac=true")
            || compact_t.contains("issue_client_certificate=true")
            || trim_low.contains("source_ranges")
            || compact_t.contains("ipv4_enabled=true")
            || compact_t.contains("require_ssl=false")
            || compact_t.contains("roles/owner")
            || compact_t.contains("roles/editor")
            || compact_t.contains("enable_secure_boot=false")
            || compact_t.contains("enable_vtpm=false")
            || compact_t.contains("mode:permissive")
            || compact_t.contains("mode:disable")
            || compact_t.contains("disableadmin:false")
            || trim_low.contains("clusterresourcewhitelist")
            || compact_t.contains("tls.enabled:false")
            || compact_t.contains("auth.enabled:false")
            || compact_t.contains("rbac.create:false")
            || compact_t.contains("egress:[{}]")
            || compact_t.contains("ingress:[{}]")
            || compact_t.starts_with("externalips:")
            || compact_t.starts_with("hostaliases:")
            || compact_t.contains("pod-security.kubernetes.io/enforce:")
            || trim_low.contains("preinstall")
            || trim_low.contains("postinstall")
            || compact_t.contains("strict-ssl=false")
            || trim_low.contains("_authtoken=")
            || trim_low.contains("registry=http://")
            || compact_t.contains("allowinsecureprotocol=true")
            || trim_low.contains("--trusted-host")
            || trim_low.contains("--extra-index-url")
            || trim_low.contains("cleartextpassword")
            || trim_low.contains("git::http://")
            || trim_low.contains("ci_job_token")
            || trim_low.contains("system.accesstoken")
            || trim_low.contains("${params.")
            || trim_low.contains("@volatile")
            || compact_t.contains("network_mode:host")
            || compact_t.contains("network_mode:\"host\"")
            || compact_t.contains("allow_failure:true")
            || trim_low.contains("iamrolestatements");
        if is_wave13_iac && !is_wave12_iac {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "iac.wave13_directive",
                &format!("{}::L{line_no}::wave13_iac", unit.path),
                "MultiCloudSupplyChainDirective",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Wave-21/22 IaC: Emit compact IacResource node for Cloud IAM/K8s Drift, Storage/KMS, IMDSv1, and Container Build Secrets
        let is_wave22_iac = trim_low.contains("sts:assumerole")
            || trim_low.contains("role_definition_name")
            || trim_low.contains("google_service_account_key")
            || compact_t.contains("failurepolicy:ignore")
            || trim_low.contains("encryptionconfiguration")
            || compact_t.contains("automountserviceaccounttoken:true")
            || trim_low.contains("configuration-snippet")
            || trim_low.contains("server-snippet")
            || compact_t.contains("versioning_enabled=false")
            || compact_t.contains("deletion_window_in_days=0")
            || compact_t.contains("deletion_window_in_days=1")
            || compact_t.contains("http_put_response_hop_limit=")
            || trim_low.starts_with("add http://")
            || trim_low.starts_with("add https://")
            || trim_low.starts_with("arg ")
            || trim_low.starts_with("env ")
            || compact_t.contains("encrypt=false")
            || compact_t.contains("seccompprofile:")
            || compact_t.contains("procmount:unmasked")
            || compact_t.contains("shareprocessnamespace:true")
            || compact_t.contains("network_policy_default_deny=false")
            || compact_t.contains("pid:\"host\"")
            || compact_t.contains("pid:host")
            || trim_low.contains("network_acls")
            || compact_t.contains("private_cluster_enabled=false")
            || trim_low.contains("download-artifact")
            || trim_low.contains("helm_secret_password")
            || compact_t.contains("xpack.security.enabled:false")
            || trim_low.contains("protected-mode no");
        if is_wave22_iac && !is_wave12_iac && !is_wave13_iac {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "iac.wave22_directive",
                &format!("{}::L{line_no}::wave22_iac", unit.path),
                "EnterpriseCloudIamK8sDirective",
                wf_fn,
                span,
                trimmed,
            );
        }

        // Untrusted GitHub Actions expression source (`github.event.*`)
        if trimmed.contains("${{")
            && (trimmed.contains("github.event.issue.")
                || trimmed.contains("github.event.pull_request.")
                || trimmed.contains("github.event.comment.")
                || trimmed.contains("github.head_ref")
                || trimmed.contains("inputs."))
        {
            let src_node = edb.add_node(
                NodeKind::WorkflowStep,
                Language::IaCWorkflow,
                "github.event.untrusted",
                &format!("{}::L{line_no}::gh_event", unit.path),
                "WorkflowUntrustedInput",
                wf_fn,
                span,
                trimmed,
            );
            if let Some(colon) = trimmed.find(':') {
                let key = trimmed[..colon].trim();
                if !key.is_empty() && key != "run" {
                    env_vars.insert(key.to_owned(), src_node);
                }
            }
            if trimmed.starts_with("run:") || trimmed.starts_with("- run:") {
                let sink = edb.add_node(
                    NodeKind::CallSite,
                    Language::IaCWorkflow,
                    "workflow.run_shell",
                    "github.actions.run",
                    "ShellExec",
                    wf_fn,
                    span,
                    trimmed,
                );
                edb.add_edge(
                    src_node,
                    sink,
                    EdgeKind::CrossBoundaryFlow,
                    "",
                    0,
                    "",
                    SemanticTier::TierAPureRust,
                );
            }
        } else if trimmed.starts_with("run:") || trimmed.starts_with("- run:") {
            let run_node = edb.add_node(
                NodeKind::CallSite,
                Language::IaCWorkflow,
                "workflow.run_shell",
                "github.actions.run",
                "ShellExec",
                wf_fn,
                span,
                trimmed,
            );
            for (k, &src_id) in &env_vars {
                if trimmed.contains(&format!("${k}")) || trimmed.contains(&format!("${{{k}}}")) {
                    edb.add_edge(
                        src_id,
                        run_node,
                        EdgeKind::CrossBoundaryFlow,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
            }
            // Cross-boundary link: if workflow invokes a repository script (`python scripts/foo.py`), link into code!
            for (script_path, &entry_node) in script_entry_nodes {
                if trimmed.contains(script_path.as_str()) {
                    for &src_id in env_vars.values() {
                        edb.add_edge(
                            src_id,
                            entry_node,
                            EdgeKind::CrossBoundaryFlow,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
            }
        } else if trimmed.contains("privileged: true")
            || trimmed.contains("allowPrivilegeEscalation: true")
            || opens_to_any_address(trimmed)
        {
            let _ = edb.add_node(
                NodeKind::IacResource,
                Language::IaCWorkflow,
                "iac.insecure_config",
                &format!("{}::L{line_no}", unit.path),
                "IacMisconfig",
                wf_fn,
                span,
                trimmed,
            );
        }
    }
}

/// Whether a line of configuration gives a rule the source `0.0.0.0/0`. A script that rejects the
/// value, a message or a description that mentions it, and the destination of a default route do not.
pub(super) fn opens_to_any_address(line: &str) -> bool {
    const ANY: &str = "0.0.0.0/0";
    let low = line.to_ascii_lowercase();
    let is_text = low.starts_with(['#', '/']) || ["echo ", "die ", "printf ", "log "].iter().any(|k| low.starts_with(k));
    let is_route = ["next_hop", "next-hop", "nexthop", "route"].iter().any(|k| low.contains(k));
    if is_text || is_route || low.contains("==") || low.contains("!=") {
        return false;
    }
    low.match_indices(ANY).any(|(at, _)| {
        let before = low[..at].trim_end_matches(['"', '\'', '[', ' ', '(', '\\']);
        let after = &low[at + ANY.len()..];
        // The address is a whole value, not a word of a sentence.
        let ends = after.is_empty() || after.starts_with(['"', '\'', ',', ']', ' ', '\\', ')', '}']);
        let prose = after.trim_start_matches(['"', '\'', ' ']).starts_with(|c: char| c.is_alphabetic());
        let listed_item = before == "-" || before.is_empty();
        let assigned = before.ends_with([':', '=']) || before.ends_with(',');
        let flag = before.rsplit(' ').next().is_some_and(|w| w.starts_with("--"));
        let key = low.split([':', '=']).next().unwrap_or("");
        let described = low.contains("\"any\"")
            || ["description", "display_name", "message", "summary", "title"].iter().any(|k| key.contains(k));
        ends && !described && (flag || (!prose && (listed_item || assigned)))
    })
}

/// Extracts all source units across 8 ecosystems into one unified, finalized `CodeEdb`.
#[must_use]
pub fn extract_units_to_edb(units: &[SourceUnit]) -> CodeEdb {
    let empty_props = BTreeMap::new();
    extract_units_with_props(units, &empty_props)
}

/// Returns the parent directory if `path` is a numbered JS template fragment (e.g. `.../01-foo.js`,
/// `.../10b-bar.js`) that may be concatenated in order inside a single `<script>` IIFE wrapper.
pub(super) fn numbered_js_fragment_dir(path: &str) -> Option<&str> {
    if !path.ends_with(".js") {
        return None;
    }
    let (dir, fname) = path.rsplit_once('/')?;
    let bytes = fname.as_bytes();
    if bytes.len() >= 4 && bytes[0].is_ascii_digit() && bytes[1].is_ascii_digit() {
        let rest = &fname[2..];
        if rest.starts_with('-')
            || (rest.len() >= 2 && rest.as_bytes()[0].is_ascii_lowercase() && rest.as_bytes()[1] == b'-')
        {
            return Some(dir);
        }
    }
    None
}

/// Extracts a single AST-supported code unit into an isolated mini-`CodeEdb` for lock-free
/// multi-threaded LPT Pass-1 extraction (returns `None` if legacy line-fallback is required).
pub(super) fn extract_single_code_unit_isolated(
    unit: &SourceUnit,
    resource_props: &BTreeMap<String, String>,
) -> Option<(CodeEdb, Vec<PendingCall>)> {
    let mut sub_edb = CodeEdb::new();
    // Reserve `SymId(0) == ""` so default empty `field_key` / `sanitizer_domain` never alias `unit.path`!
    let _ = sub_edb.intern("");
    let mut sub_fn_by_bare: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut sub_fn_by_qual: BTreeMap<String, usize> = BTreeMap::new();
    let mut sub_next_cs = 1_u32;
    let mut sub_calls: Vec<PendingCall> = Vec::new();

    let file_id = sub_edb.intern(&unit.path);
    let file_span = SourceSpan {
        file_id,
        start_line: 1,
        start_col: 1,
        end_line: u32::try_from(unit.content.lines().count().max(1)).unwrap_or(1),
        end_col: 1,
    };
    let file_node = sub_edb.add_node(
        NodeKind::File,
        unit.language,
        &unit.path,
        &unit.path,
        "File",
        0,
        file_span,
        &unit.path,
    );

    if matches!(
        unit.language,
        Language::Kotlin | Language::Php | Language::Ruby | Language::Swift
    ) {
        let _ = crate::structured_polyglot_ast::extract_structured_polyglot_unit(
            &unit.path,
            &unit.content,
            unit.language,
            &mut sub_edb,
        );
        return Some((sub_edb, sub_calls));
    }

    if unit.language == Language::Rust {
        let mut rust_calls: Vec<RustPendingCall> = Vec::new();
        if extract_rust_syn_file(
            &unit.path,
            &unit.content,
            file_id,
            file_node,
            &mut sub_edb,
            &mut rust_calls,
            &mut sub_fn_by_bare,
            &mut sub_fn_by_qual,
            &mut sub_next_cs,
        ) {
            for rc in rust_calls {
                sub_calls.push(PendingCall {
                    call_node_id: rc.call_node_id,
                    call_site_id: rc.call_site_id,
                    callee_name: rc.callee_name,
                    arg_nodes: rc.arg_nodes,
                    lhs_node: rc.lhs_node,
                    enclosing_fn: rc.enclosing_fn,
                });
            }
            return Some((sub_edb, sub_calls));
        }
        return None;
    }

    let mut ts_calls: Vec<TsPendingCall> = Vec::new();
    if extract_treesitter_file(
        &unit.path,
        &unit.content,
        unit.language,
        file_id,
        file_node,
        &mut sub_edb,
        &mut ts_calls,
        &mut sub_fn_by_bare,
        &mut sub_fn_by_qual,
        &mut sub_next_cs,
        resource_props,
    ) {
        for tc in ts_calls {
            sub_calls.push(PendingCall {
                call_node_id: tc.call_node_id,
                call_site_id: tc.call_site_id,
                callee_name: tc.callee_name,
                arg_nodes: tc.arg_nodes,
                lhs_node: tc.lhs_node,
                enclosing_fn: tc.enclosing_fn,
            });
        }
        return Some((sub_edb, sub_calls));
    }
    None
}

/// Merges a pre-extracted single-unit mini-`CodeEdb` into the global `CodeEdb` deterministically.
#[allow(clippy::too_many_arguments)]
pub(super) fn merge_isolated_unit_into_edb(
    sub_edb: CodeEdb,
    sub_calls: Vec<PendingCall>,
    unit_path: &str,
    edb: &mut CodeEdb,
    pending_calls: &mut Vec<PendingCall>,
    fn_by_bare: &mut BTreeMap<String, Vec<usize>>,
    fn_by_qual: &mut BTreeMap<String, usize>,
    script_entry_nodes: &mut BTreeMap<String, u32>,
    next_call_site_id: &mut u32,
) {
    let base_node = u32::try_from(edb.nodes.len()).unwrap_or(u32::MAX);
    let base_cs = *next_call_site_id;
    let mut max_local_cs = 0_u32;

    let mut sym_map: Vec<SymId> = Vec::with_capacity(sub_edb.interner.len());
    for i in 0..sub_edb.interner.len() {
        let s = sub_edb.interner.resolve(SymId(u32::try_from(i).unwrap_or(0)));
        sym_map.push(edb.intern(s));
    }
    let remap_sym = |s: SymId| -> SymId { sym_map.get(s.0 as usize).copied().unwrap_or(SymId(0)) };

    edb.nodes.reserve(sub_edb.nodes.len());
    for mut n in sub_edb.nodes {
        n.id = base_node.saturating_add(n.id);
        if n.enclosing_fn != 0 || n.kind != NodeKind::File {
            n.enclosing_fn = base_node.saturating_add(n.enclosing_fn);
        }
        n.name = remap_sym(n.name);
        n.qual_name = remap_sym(n.qual_name);
        n.type_name = remap_sym(n.type_name);
        n.span.file_id = remap_sym(n.span.file_id);
        n.code_snippet = remap_sym(n.code_snippet);
        for g in &mut n.active_guards {
            *g = remap_sym(*g);
        }
        for sd in &mut n.sanitizer_domains {
            *sd = remap_sym(*sd);
        }
        n.field_key = remap_sym(n.field_key);
        if let Some(ref mut cs) = n.const_str {
            *cs = remap_sym(*cs);
        }
        if n.kind == NodeKind::File {
            script_entry_nodes.insert(unit_path.to_owned(), n.id);
        }
        edb.nodes.push(n);
    }

    edb.edges.reserve(sub_edb.edges.len());
    for mut e in sub_edb.edges {
        e.src = base_node.saturating_add(e.src);
        e.dst = base_node.saturating_add(e.dst);
        e.field_key = remap_sym(e.field_key);
        e.sanitizer_domain = remap_sym(e.sanitizer_domain);
        if e.call_site_id != 0 {
            max_local_cs = max_local_cs.max(e.call_site_id);
            e.call_site_id = base_cs.saturating_add(e.call_site_id);
        }
        edb.edges.push(e);
    }

    for mut fm in sub_edb.functions {
        let bare_str = sub_edb.interner.resolve(fm.bare_name).to_owned();
        let qual_str = sub_edb.interner.resolve(fm.qual_name).to_owned();
        fm.fn_node_id = base_node.saturating_add(fm.fn_node_id);
        fm.qual_name = remap_sym(fm.qual_name);
        fm.bare_name = remap_sym(fm.bare_name);
        fm.file_id = remap_sym(fm.file_id);
        for p in &mut fm.param_node_ids {
            *p = base_node.saturating_add(*p);
        }
        for r in &mut fm.return_node_ids {
            *r = base_node.saturating_add(*r);
        }
        let fn_idx = edb.functions.len();
        edb.functions.push(fm);
        fn_by_bare.entry(bare_str).or_default().push(fn_idx);
        fn_by_qual.insert(qual_str, fn_idx);
    }

    for mut pc in sub_calls {
        pc.call_node_id = base_node.saturating_add(pc.call_node_id);
        if pc.call_site_id != 0 {
            max_local_cs = max_local_cs.max(pc.call_site_id);
            pc.call_site_id = base_cs.saturating_add(pc.call_site_id);
        }
        for a in &mut pc.arg_nodes {
            *a = base_node.saturating_add(*a);
        }
        if let Some(ref mut lhs) = pc.lhs_node {
            *lhs = base_node.saturating_add(*lhs);
        }
        pc.enclosing_fn = base_node.saturating_add(pc.enclosing_fn);
        pending_calls.push(pc);
    }

    for cl in sub_edb.coverage_limits {
        edb.add_coverage_limit(cl.code, cl.detail);
    }

    *next_call_site_id = base_cs.saturating_add(max_local_cs).saturating_add(1);
}

#[cfg(test)]
mod tests {
    use super::opens_to_any_address;

    #[test]
    fn only_a_rule_value_opens_to_any_address() {
        for line in [
            "cidr_blocks = [\"0.0.0.0/0\"]",
            "- 0.0.0.0/0",
            "az network nsg rule create --source-address-prefixes 0.0.0.0/0",
            "source_ranges: [\"0.0.0.0/0\"]",
        ] {
            assert!(opens_to_any_address(line), "{line}");
        }
        for line in [
            "# never use 0.0.0.0/0 here",
            "if [[ \"$cidr\" == \"0.0.0.0/0\" ]]; then",
            "die \"0.0.0.0/0 is not allowed\"",
            "description = \"Set to 0.0.0.0/0 to allow everyone\"",
            "route { address_prefix = \"0.0.0.0/0\" }",
        ] {
            assert!(!opens_to_any_address(line), "{line}");
        }
    }
}
