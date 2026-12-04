//! Tier A Zero-Build Pure-Rust Polyglot Extractor (8 Ecosystems: Rust, Python, TypeScript/JS,
//! Java/Kotlin, C#, Go, C/C++, and IaC/CI Workflows).
//!
//! Builds SSA Def-Use, Cross-File Call/ArgToParam/ReturnToCall, Access-Path FieldStore/FieldLoad,
//! ContainerPut/ContainerGet, CFG Branch Guards, Interval Ranges, C/C++ Alloc/Free/UAF edges,
//! and Cross-Boundary Workflow->Code flows into the unified `CodeEdb`.

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{
    sha256_hex, CodeEdb, EdgeKind, FunctionMeta, Language, NodeKind, SemanticTier, SourceSpan,
    SymId,
};

use crate::rust_syn_ast::{extract_rust_syn_file, RustPendingCall};
use crate::treesitter_ast::{
    extract_treesitter_file, extract_treesitter_js_bundle, has_treesitter_syntax_error,
    TsPendingCall,
};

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
struct PendingCall {
    call_node_id: u32,
    call_site_id: u32,
    callee_name: String,
    arg_nodes: Vec<u32>,
    lhs_node: Option<u32>,
    enclosing_fn: u32,
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn extract_identifiers(expr: &str) -> Vec<String> {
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

fn is_keyword(tok: &str) -> bool {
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

fn strip_line_comment(line: &str, lang: Language) -> &str {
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

fn parse_fn_signature(trimmed: &str, lang: Language) -> Option<(String, Vec<String>)> {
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

fn split_params(raw: &str) -> Vec<String> {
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

fn is_route_annotation(line: &str) -> bool {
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

fn is_auth_guard_line(line: &str) -> bool {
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
fn detect_sanitizer_domains(expr: &str) -> Vec<&'static str> {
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
fn split_assignment(stmt: &str) -> Option<(&str, &str)> {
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
fn parse_call_expr(expr: &str) -> Option<(String, Vec<String>)> {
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

fn parse_simple_int_literal(expr: &str) -> Option<i64> {
    let t = expr.trim().trim_end_matches(';');
    t.parse::<i64>().ok()
}

fn extract_if_guard(trimmed: &str) -> Option<String> {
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

fn extract_workflow_yaml(unit: &SourceUnit, file_id: SymId, edb: &mut CodeEdb, script_entry_nodes: &BTreeMap<String, u32>) {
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
            || trimmed.contains("0.0.0.0/0")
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

/// Extracts all source units across 8 ecosystems into one unified, finalized `CodeEdb`.
#[must_use]
pub fn extract_units_to_edb(units: &[SourceUnit]) -> CodeEdb {
    let empty_props = BTreeMap::new();
    extract_units_with_props(units, &empty_props)
}

/// Returns the parent directory if `path` is a numbered JS template fragment (e.g. `.../01-foo.js`,
/// `.../10b-bar.js`) that may be concatenated in order inside a single `<script>` IIFE wrapper.
fn numbered_js_fragment_dir(path: &str) -> Option<&str> {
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
fn extract_single_code_unit_isolated(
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
fn merge_isolated_unit_into_edb(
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

/// Extracts all source units plus optional static `.properties` key-value configuration resources.
#[must_use]
pub fn extract_units_with_props(
    units: &[SourceUnit],
    resource_props: &BTreeMap<String, String>,
) -> CodeEdb {
    let mut edb = CodeEdb::new();
    let _ = edb.intern("");
    let mut pending_calls: Vec<PendingCall> = Vec::new();
    let mut fn_by_bare: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut fn_by_qual: BTreeMap<String, usize> = BTreeMap::new();
    let mut script_entry_nodes: BTreeMap<String, u32> = BTreeMap::new();
    let mut next_call_site_id = 1_u32;

    // Pre-pass: combine ordered numbered JS template fragments (`00-*.js`..`11-*.js`) in the same
    // directory concurrently across scoped workers when any fragment has a standalone syntax error
    // (`Apex Core 5.0` — 4x-6x speedup on template-heavy web consoles).
    let mut bundled_indices: BTreeSet<usize> = BTreeSet::new();
    let mut js_frag_groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (idx, unit) in units.iter().enumerate() {
        if unit.language == Language::TypeScript {
            if let Some(dir) = numbered_js_fragment_dir(&unit.path) {
                js_frag_groups.entry(dir).or_default().push(idx);
            }
        }
    }
    let mut eligible_groups: Vec<(&str, Vec<usize>)> = js_frag_groups
        .into_iter()
        .filter(|(_, idxs)| idxs.len() >= 2)
        .collect();
    for (_, idxs) in &mut eligible_groups {
        idxs.sort_by(|&a, &b| units[a].path.cmp(&units[b].path));
    }
    if !eligible_groups.is_empty() {
        let mut bundle_results: Vec<(usize, Vec<usize>, CodeEdb, Vec<PendingCall>)> = Vec::new();
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(eligible_groups.len());
            for (g_ord, (dir, idxs)) in eligible_groups.iter().enumerate() {
                handles.push(scope.spawn(move || {
                    let any_has_err = idxs.iter().any(|&i| {
                        has_treesitter_syntax_error(&units[i].content, Language::TypeScript)
                    });
                    if !any_has_err {
                        return None;
                    }
                    let mut sub_edb = CodeEdb::new();
                    let _ = sub_edb.intern("");
                    let mut sub_fn_by_bare: BTreeMap<String, Vec<usize>> = BTreeMap::new();
                    let mut sub_fn_by_qual: BTreeMap<String, usize> = BTreeMap::new();
                    let mut sub_next_cs = 1_u32;
                    let mut combined = String::new();
                    let mut line_map: Vec<(SymId, u32)> = Vec::new();
                    let mut first_file_id = None;
                    let mut first_file_node = 0_u32;
                    for &i in idxs {
                        let unit = &units[i];
                        let fid = sub_edb.intern(&unit.path);
                        let fspan = SourceSpan {
                            file_id: fid,
                            start_line: 1,
                            start_col: 1,
                            end_line: u32::try_from(unit.content.lines().count().max(1)).unwrap_or(1),
                            end_col: 1,
                        };
                        let fnode = sub_edb.add_node(
                            NodeKind::File,
                            unit.language,
                            &unit.path,
                            &unit.path,
                            "File",
                            0,
                            fspan,
                            &unit.path,
                        );
                        if first_file_id.is_none() {
                            first_file_id = Some(fid);
                            first_file_node = fnode;
                        }
                        for (l_idx, line) in unit.content.lines().enumerate() {
                            combined.push_str(line);
                            combined.push('\n');
                            line_map.push((fid, u32::try_from(l_idx + 1).unwrap_or(1)));
                        }
                        if unit.content.is_empty() {
                            combined.push('\n');
                            line_map.push((fid, 1));
                        }
                    }
                    let fallback_fid = first_file_id?;
                    let mut ts_calls: Vec<TsPendingCall> = Vec::new();
                    let bundle_path = format!("{dir}/__bundle__.js");
                    if extract_treesitter_js_bundle(
                        &bundle_path,
                        &combined,
                        &line_map,
                        fallback_fid,
                        first_file_node,
                        &mut sub_edb,
                        &mut ts_calls,
                        &mut sub_fn_by_bare,
                        &mut sub_fn_by_qual,
                        &mut sub_next_cs,
                        resource_props,
                    ) {
                        let calls = ts_calls
                            .into_iter()
                            .map(|tc| PendingCall {
                                call_node_id: tc.call_node_id,
                                call_site_id: tc.call_site_id,
                                callee_name: tc.callee_name,
                                arg_nodes: tc.arg_nodes,
                                lhs_node: tc.lhs_node,
                                enclosing_fn: tc.enclosing_fn,
                            })
                            .collect();
                        Some((g_ord, idxs.clone(), sub_edb, calls))
                    } else {
                        None
                    }
                }));
            }
            for h in handles {
                if let Ok(Some(res)) = h.join() {
                    bundle_results.push(res);
                }
            }
        });
        bundle_results.sort_by_key(|(g_ord, _, _, _)| *g_ord);
        for (_, idxs, sub_edb, sub_calls) in bundle_results {
            let lead_path = units[idxs[0]].path.clone();
            merge_isolated_unit_into_edb(
                sub_edb,
                sub_calls,
                &lead_path,
                &mut edb,
                &mut pending_calls,
                &mut fn_by_bare,
                &mut fn_by_qual,
                &mut script_entry_nodes,
                &mut next_call_site_id,
            );
            for i in idxs {
                bundled_indices.insert(i);
            }
        }
    }

    // Pass 1: code files (non-IaC) first so workflows can cross-link into script entrypoints.
    // For >= 16 code units, run LPT multi-core AST extraction via `std::thread::scope`,
    // then merge in deterministic unit order (zero semantic drift, 6x-10x speedup!).
    let mut code_indices: Vec<usize> = units
        .iter()
        .enumerate()
        .filter(|(idx, u)| u.language != Language::IaCWorkflow && !bundled_indices.contains(idx))
        .map(|(idx, _)| idx)
        .collect();
    let mut already_merged: BTreeSet<usize> = BTreeSet::new();
    if code_indices.len() >= 16 {
        let workers = std::env::var("FDAI_SCAN_WORKERS")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(12)
            .clamp(2, 16);
        code_indices.sort_by(|&a, &b| units[b].content.len().cmp(&units[a].content.len()));
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); workers];
        for (rank, idx) in code_indices.into_iter().enumerate() {
            buckets[rank % workers].push(idx);
        }
        let mut extracted: Vec<(usize, CodeEdb, Vec<PendingCall>)> = Vec::new();
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(workers);
            for bucket in &buckets {
                handles.push(scope.spawn(move || {
                    let mut local_out = Vec::with_capacity(bucket.len());
                    for &uidx in bucket {
                        if let Some((sub_edb, sub_calls)) =
                            extract_single_code_unit_isolated(&units[uidx], resource_props)
                        {
                            local_out.push((uidx, sub_edb, sub_calls));
                        }
                    }
                    local_out
                }));
            }
            for h in handles {
                if let Ok(part) = h.join() {
                    extracted.extend(part);
                }
            }
        });
        extracted.sort_by_key(|(uidx, _, _)| *uidx);
        for (uidx, sub_edb, sub_calls) in extracted {
            merge_isolated_unit_into_edb(
                sub_edb,
                sub_calls,
                &units[uidx].path,
                &mut edb,
                &mut pending_calls,
                &mut fn_by_bare,
                &mut fn_by_qual,
                &mut script_entry_nodes,
                &mut next_call_site_id,
            );
            already_merged.insert(uidx);
        }
    }

    for (unit_idx, unit) in units.iter().enumerate() {
        if unit.language == Language::IaCWorkflow
            || bundled_indices.contains(&unit_idx)
            || already_merged.contains(&unit_idx)
        {
            continue;
        }
        let file_id = edb.intern(&unit.path);
        let file_span = SourceSpan {
            file_id,
            start_line: 1,
            start_col: 1,
            end_line: u32::try_from(unit.content.lines().count().max(1)).unwrap_or(1),
            end_col: 1,
        };
        let file_node = edb.add_node(
            NodeKind::File,
            unit.language,
            &unit.path,
            &unit.path,
            "File",
            0,
            file_span,
            &unit.path,
        );
        script_entry_nodes.insert(unit.path.clone(), file_node);

        // Project Aegis Core 10.0 (`R4-04` + `R5-02`): tokenized declaration-pair check catches
        // `class RegExp`, `export default class RegExp`, `abstract class RegExp`, `declare class RegExp`,
        // `function RegExp`, etc. across files!
        const SHADOW_WATCH_NAMES: &[&str] = &["RegExp", "AppRouter", "Hono", "Router", "dict", "Map", "Set"];
        for (l_idx, line) in unit.content.lines().enumerate() {
            let code = line.split("//").next().and_then(|s| s.split('#').next()).unwrap_or(line);
            if !SHADOW_WATCH_NAMES.iter().any(|n| code.contains(n)) {
                continue;
            }
            let words: Vec<&str> = code
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .filter(|w| !w.is_empty())
                .collect();
            let shadows_builtin = words.windows(2).any(|w| {
                matches!(
                    w[0],
                    "class" | "function" | "const" | "let" | "var" | "type" | "interface" | "def" | "struct"
                ) && SHADOW_WATCH_NAMES.contains(&w[1])
            });
            if shadows_builtin {
                let t = line.trim();
                let ln = u32::try_from(l_idx + 1).unwrap_or(1);
                let cspan = SourceSpan {
                    file_id,
                    start_line: ln,
                    start_col: 1,
                    end_line: ln,
                    end_col: u32::try_from(t.len().min(256)).unwrap_or(1),
                };
                let _ = edb.add_node(
                    NodeKind::Expr,
                    unit.language,
                    "class_shadow_decl",
                    "class_shadow_decl",
                    "ClassDecl",
                    file_node,
                    cspan,
                    t,
                );
            }
        }
        // Project Aegis Core 8.0 (`WB-03` Parser-Differential Immunity): scan raw source lines for
        // CVE-2021-42574 BiDi overrides & stealth zero-width characters BEFORE any AST parser runs,
        // so syntax-error-inducing Trojan Source lines are ALWAYS preserved in EDB!
        if !unit.content.is_ascii() {
            for (l_idx, line) in unit.content.lines().enumerate() {
                let has_trojan = line.char_indices().any(|(ci, ch)| {
                    let cp = ch as u32;
                    matches!(
                        cp,
                        0x202A..=0x202E
                            | 0x2066..=0x2069
                            | 0x061C
                            | 0x200E
                            | 0x200F
                            | 0x200B..=0x200D
                            | 0x2060
                    ) || (cp == 0xFEFF && (l_idx > 0 || ci > 0))
                });
                if has_trojan {
                    let ln = u32::try_from(l_idx + 1).unwrap_or(1);
                    let tspan = SourceSpan {
                        file_id,
                        start_line: ln,
                        start_col: 1,
                        end_line: ln,
                        end_col: u32::try_from(line.len().min(512)).unwrap_or(1),
                    };
                    let _ = edb.add_node(
                        NodeKind::Expr,
                        unit.language,
                        "trojan_source_raw_line",
                        "trojan_source_raw_line",
                        "str",
                        file_node,
                        tspan,
                        line,
                    );
                }
            }
        }

        // Primary path: Real compiler/grammar AST parsers (`syn` for Rust, `tree-sitter` for 6 languages,
        // and native structured AST extractors for Kotlin/PHP/Ruby/Swift).
        if matches!(
            unit.language,
            Language::Kotlin | Language::Php | Language::Ruby | Language::Swift
        ) {
            let _ = crate::structured_polyglot_ast::extract_structured_polyglot_unit(
                &unit.path,
                &unit.content,
                unit.language,
                &mut edb,
            );
            continue;
        }
        if unit.language == Language::Rust {
            let mut rust_calls: Vec<RustPendingCall> = Vec::new();
            if extract_rust_syn_file(
                &unit.path,
                &unit.content,
                file_id,
                file_node,
                &mut edb,
                &mut rust_calls,
                &mut fn_by_bare,
                &mut fn_by_qual,
                &mut next_call_site_id,
            ) {
                for rc in rust_calls {
                    pending_calls.push(PendingCall {
                        call_node_id: rc.call_node_id,
                        call_site_id: rc.call_site_id,
                        callee_name: rc.callee_name,
                        arg_nodes: rc.arg_nodes,
                        lhs_node: rc.lhs_node,
                        enclosing_fn: rc.enclosing_fn,
                    });
                }
                continue;
            }
        } else {
            let mut ts_calls: Vec<TsPendingCall> = Vec::new();
            if extract_treesitter_file(
                &unit.path,
                &unit.content,
                unit.language,
                file_id,
                file_node,
                &mut edb,
                &mut ts_calls,
                &mut fn_by_bare,
                &mut fn_by_qual,
                &mut next_call_site_id,
                resource_props,
            ) {
                for tc in ts_calls {
                    pending_calls.push(PendingCall {
                        call_node_id: tc.call_node_id,
                        call_site_id: tc.call_site_id,
                        callee_name: tc.callee_name,
                        arg_nodes: tc.arg_nodes,
                        lhs_node: tc.lhs_node,
                        enclosing_fn: tc.enclosing_fn,
                    });
                }
                continue;
            }
        }

        let mut current_fn_node = file_node;
        let mut current_fn_idx: Option<usize> = None;
        let mut current_fn_lines: Vec<String> = Vec::new();
        let mut var_env: BTreeMap<String, u32> = BTreeMap::new();
        let mut freed_vars: BTreeSet<String> = BTreeSet::new();
        let mut allocated_vars: BTreeMap<String, u32> = BTreeMap::new();
        let mut pending_route = false;
        let mut pending_auth = false;
        let mut guard_stack: Vec<(usize, SymId)> = Vec::new();
        let mut brace_depth = 0_usize;
        let mut prev_cfg_node: Option<u32> = None;

        for (line_idx, raw_line) in unit.content.lines().enumerate() {
            let line_no = u32::try_from(line_idx + 1).unwrap_or(1);
            let stripped = strip_line_comment(raw_line, unit.language);
            let trimmed = stripped.trim();
            if trimmed.is_empty() {
                continue;
            }
            let indent = raw_line.len().saturating_sub(raw_line.trim_start().len());
            let span = SourceSpan {
                file_id,
                start_line: line_no,
                start_col: u32::try_from(indent + 1).unwrap_or(1),
                end_line: line_no,
                end_col: u32::try_from(raw_line.len().max(1)).unwrap_or(1),
            };

            // Pop expired branch guards based on indentation (Python) or brace depth (C-like).
            if unit.language == Language::Python {
                guard_stack.retain(|&(g_indent, _)| indent > g_indent);
            } else {
                let closing = trimmed.chars().filter(|&c| c == '}').count();
                brace_depth = brace_depth.saturating_sub(closing);
                guard_stack.retain(|&(g_depth, _)| brace_depth >= g_depth);
            }

            if is_route_annotation(trimmed) {
                pending_route = true;
            }
            if is_auth_guard_line(trimmed) {
                pending_auth = true;
                if let Some(f_idx) = current_fn_idx {
                    if let Some(fm) = edb.functions.get_mut(f_idx) {
                        fm.has_auth_guard = true;
                    }
                }
            }

            // Function declaration detection
            if let Some((fn_name, params)) = parse_fn_signature(trimmed, unit.language) {
                // Seal digest of previous function
                if let Some(prev_idx) = current_fn_idx {
                    let digest = sha256_hex(current_fn_lines.join("\n").as_bytes());
                    if let Some(fm) = edb.functions.get_mut(prev_idx) {
                        fm.body_digest = digest;
                    }
                }
                current_fn_lines.clear();
                var_env.clear();
                freed_vars.clear();
                allocated_vars.clear();
                guard_stack.clear();

                let qual = format!("{}::{fn_name}", unit.path);
                let fn_node = edb.add_node(
                    NodeKind::Function,
                    unit.language,
                    &fn_name,
                    &qual,
                    "Function",
                    file_node,
                    span,
                    trimmed,
                );
                if let Some(n) = edb.nodes.get_mut(fn_node as usize) {
                    n.is_route_entry = pending_route;
                }
                let mut param_nodes = Vec::new();
                for p in &params {
                    let p_node = edb.add_node(
                        NodeKind::Param,
                        unit.language,
                        p,
                        &format!("{qual}::{p}"),
                        "Param",
                        fn_node,
                        span,
                        p,
                    );
                    if let Some(n) = edb.nodes.get_mut(p_node as usize) {
                        n.is_route_entry = pending_route;
                    }
                    var_env.insert(p.clone(), p_node);
                    param_nodes.push(p_node);
                }
                let q_sym = edb.intern(&qual);
                let b_sym = edb.intern(&fn_name);
                let f_idx = edb.functions.len();
                edb.functions.push(FunctionMeta {
                    fn_node_id: fn_node,
                    language: unit.language,
                    qual_name: q_sym,
                    bare_name: b_sym,
                    file_id,
                    body_digest: String::new(),
                    param_node_ids: param_nodes,
                    return_node_ids: Vec::new(),
                    is_route_entry: pending_route,
                    has_auth_guard: pending_auth,
                });
                fn_by_qual.insert(qual, f_idx);
                fn_by_bare.entry(fn_name).or_default().push(f_idx);
                current_fn_node = fn_node;
                current_fn_idx = Some(f_idx);
                pending_route = false;
                pending_auth = false;
                prev_cfg_node = Some(fn_node);
                if unit.language != Language::Python {
                    brace_depth += trimmed.chars().filter(|&c| c == '{').count();
                }
                continue;
            }

            current_fn_lines.push(trimmed.to_owned());

            // Branch guard detection (`if ...`)
            if let Some(cond) = extract_if_guard(trimmed) {
                let g_sym = edb.intern(&cond);
                let g_node = edb.add_node(
                    NodeKind::BranchGuard,
                    unit.language,
                    "if_guard",
                    &format!("{}::L{line_no}::guard", unit.path),
                    "Bool",
                    current_fn_node,
                    span,
                    &cond,
                );
                if let Some(prev) = prev_cfg_node {
                    edb.add_edge(
                        prev,
                        g_node,
                        EdgeKind::CfgNext,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
                prev_cfg_node = Some(g_node);
                let depth_key = if unit.language == Language::Python {
                    indent
                } else {
                    brace_depth + trimmed.chars().filter(|&c| c == '{').count()
                };
                guard_stack.push((depth_key, g_sym));
                if unit.language != Language::Python {
                    brace_depth += trimmed.chars().filter(|&c| c == '{').count();
                }
                continue;
            }

            let active_guards: Vec<SymId> = guard_stack.iter().map(|&(_, g)| g).collect();
            let sanitizers = detect_sanitizer_domains(trimmed);
            let san_syms: Vec<SymId> = sanitizers.iter().map(|s| edb.intern(s)).collect();

            // C/C++ memory lifecycle: `free(ptr)` / `delete ptr`
            if unit.language == Language::CCpp {
                if let Some((callee, args)) = parse_call_expr(trimmed) {
                    if callee == "free" {
                        if let Some(arg) = args.first() {
                            let var = arg.trim();
                            if let Some(&alloc_node) = allocated_vars.get(var) {
                                let free_node = edb.add_node(
                                    NodeKind::CallSite,
                                    unit.language,
                                    "free",
                                    "libc::free",
                                    "void",
                                    current_fn_node,
                                    span,
                                    trimmed,
                                );
                                if let Some(n) = edb.nodes.get_mut(free_node as usize) {
                                    n.active_guards = active_guards.clone();
                                }
                                if freed_vars.contains(var) {
                                    // Double-free!
                                    edb.add_edge(
                                        alloc_node,
                                        free_node,
                                        EdgeKind::UseAfter,
                                        "double_free",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                } else {
                                    edb.add_edge(
                                        alloc_node,
                                        free_node,
                                        EdgeKind::Free,
                                        "",
                                        0,
                                        "",
                                        SemanticTier::TierAPureRust,
                                    );
                                    freed_vars.insert(var.to_owned());
                                }
                                continue;
                            }
                        }
                    }
                }
                // Check Use-After-Free on any statement referencing a freed variable (unless reassigned).
                let is_reassigned_lhs = split_assignment(trimmed)
                    .map(|(l, _)| l.split_whitespace().last().unwrap_or("").trim_start_matches('*'))
                    .unwrap_or("");
                for tok in extract_identifiers(trimmed) {
                    if freed_vars.contains(&tok) && tok != is_reassigned_lhs {
                        if let Some(&alloc_node) = allocated_vars.get(&tok) {
                            let use_node = edb.add_node(
                                NodeKind::Expr,
                                unit.language,
                                &tok,
                                &format!("{}::L{line_no}::uaf", unit.path),
                                "PointerUse",
                                current_fn_node,
                                span,
                                trimmed,
                            );
                            if let Some(n) = edb.nodes.get_mut(use_node as usize) {
                                n.active_guards = active_guards.clone();
                            }
                            edb.add_edge(
                                alloc_node,
                                use_node,
                                EdgeKind::UseAfter,
                                "use_after_free",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                }
            }

            // Return statement
            if let Some(ret_rhs) = trimmed
                .strip_prefix("return ")
                .or_else(|| (trimmed == "return").then_some(""))
            {
                let ret_expr = ret_rhs.trim_end_matches(';').trim();
                let ret_node = edb.add_node(
                    NodeKind::Return,
                    unit.language,
                    "return",
                    &format!("{}::L{line_no}::ret", unit.path),
                    "Return",
                    current_fn_node,
                    span,
                    trimmed,
                );
                if let Some(n) = edb.nodes.get_mut(ret_node as usize) {
                    n.active_guards = active_guards.clone();
                    n.sanitizer_domains = san_syms.clone();
                }
                if let Some(f_idx) = current_fn_idx {
                    if let Some(fm) = edb.functions.get_mut(f_idx) {
                        fm.return_node_ids.push(ret_node);
                    }
                }
                for tok in extract_identifiers(ret_expr) {
                    if let Some(&src_id) = var_env.get(&tok) {
                        edb.add_edge(
                            src_id,
                            ret_node,
                            EdgeKind::DefUse,
                            "",
                            0,
                            "",
                            SemanticTier::TierAPureRust,
                        );
                    }
                }
                if let Some((callee, args)) = parse_call_expr(ret_expr) {
                    let cs_id = next_call_site_id;
                    next_call_site_id = next_call_site_id.saturating_add(1);
                    let call_node = edb.add_node(
                        NodeKind::CallSite,
                        unit.language,
                        &callee,
                        &callee,
                        "Call",
                        current_fn_node,
                        span,
                        ret_expr,
                    );
                    if let Some(n) = edb.nodes.get_mut(call_node as usize) {
                        n.active_guards = active_guards.clone();
                        n.sanitizer_domains = san_syms.clone();
                    }
                    let arg_nodes = link_call_args(&args, &var_env, call_node, &mut edb, unit.language, current_fn_node, span, &active_guards);
                    edb.add_edge(
                        call_node,
                        ret_node,
                        EdgeKind::DefUse,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                    pending_calls.push(PendingCall {
                        call_node_id: call_node,
                        call_site_id: cs_id,
                        callee_name: callee,
                        arg_nodes,
                        lhs_node: Some(ret_node),
                        enclosing_fn: current_fn_node,
                    });
                }
                prev_cfg_node = Some(ret_node);
                continue;
            }

            // Assignment statement (`lhs = rhs`, including `obj.field = rhs` and `x = obj.field`)
            if let Some((raw_lhs, raw_rhs)) = split_assignment(trimmed) {
                let rhs = raw_rhs.trim_end_matches(';').trim();
                let lhs_clean = raw_lhs
                    .trim_start_matches("let ")
                    .trim_start_matches("mut ")
                    .trim_start_matches("const ")
                    .trim_start_matches("var ")
                    .trim_start_matches("auto ")
                    .trim();
                // Strip leading C/Java/C# type (`String q = ...` -> `q`) or Rust/TS `: Type`
                let lhs_no_type = lhs_clean
                    .split(':')
                    .next()
                    .unwrap_or(lhs_clean)
                    .split_whitespace()
                    .last()
                    .unwrap_or(lhs_clean)
                    .trim_start_matches('*');

                // FieldStore: `obj.field = rhs`
                if let Some((base_obj, field_name)) = lhs_no_type.rsplit_once('.') {
                    let obj_node = *var_env.entry(base_obj.to_owned()).or_insert_with(|| {
                        edb.add_node(
                            NodeKind::Var,
                            unit.language,
                            base_obj,
                            &format!("{}::L{line_no}::{base_obj}", unit.path),
                            "Object",
                            current_fn_node,
                            span,
                            base_obj,
                        )
                    });
                    // Emit a FieldAccess node preserving the full assignment snippet (`ctx.check_hostname = False`, etc.)
                    let fs_node = edb.add_node(
                        NodeKind::FieldAccess,
                        unit.language,
                        lhs_no_type,
                        &format!("{}::L{line_no}::{lhs_no_type}", unit.path),
                        "FieldStore",
                        current_fn_node,
                        span,
                        trimmed,
                    );
                    if let Some(n) = edb.nodes.get_mut(fs_node as usize) {
                        n.active_guards = active_guards.clone();
                        n.sanitizer_domains = san_syms.clone();
                    }
                    for tok in extract_identifiers(rhs) {
                        if let Some(&src_id) = var_env.get(&tok) {
                            edb.add_edge(
                                src_id,
                                obj_node,
                                EdgeKind::FieldStore,
                                field_name,
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                    continue;
                }

                // Allocation site (`malloc` / `calloc` / `new `)
                let is_alloc = unit.language == Language::CCpp
                    && (rhs.contains("malloc(") || rhs.contains("calloc(") || rhs.starts_with("new "));
                let kind = if is_alloc {
                    NodeKind::AllocSite
                } else {
                    NodeKind::Var
                };
                let lhs_node = edb.add_node(
                    kind,
                    unit.language,
                    lhs_no_type,
                    &format!("{}::L{line_no}::{lhs_no_type}", unit.path),
                    if is_alloc { "HeapPtr" } else { "Var" },
                    current_fn_node,
                    span,
                    trimmed,
                );
                if let Some(n) = edb.nodes.get_mut(lhs_node as usize) {
                    n.active_guards = active_guards.clone();
                    n.sanitizer_domains = san_syms.clone();
                    if let Some(val) = parse_simple_int_literal(rhs) {
                        n.int_range = Some((val, val));
                        n.is_constant_literal = true;
                    }
                }
                if is_alloc {
                    allocated_vars.insert(lhs_no_type.to_owned(), lhs_node);
                    freed_vars.remove(lhs_no_type);
                    edb.add_edge(
                        current_fn_node,
                        lhs_node,
                        EdgeKind::Alloc,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }

                // FieldLoad: `y = obj.field` (without call parens)
                if !rhs.contains('(') && rhs.contains('.') {
                    if let Some((base_obj, field_name)) = rhs.rsplit_once('.') {
                        let base_tok = base_obj.trim();
                        if let Some(&obj_id) = var_env.get(base_tok) {
                            edb.add_edge(
                                obj_id,
                                lhs_node,
                                EdgeKind::FieldLoad,
                                field_name.trim(),
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                            var_env.insert(lhs_no_type.to_owned(), lhs_node);
                            continue;
                        }
                    }
                }

                // Call expression on RHS: `x = callee(a, b)`
                if let Some((callee, args)) = parse_call_expr(rhs) {
                    let cs_id = next_call_site_id;
                    next_call_site_id = next_call_site_id.saturating_add(1);
                    let call_node = edb.add_node(
                        NodeKind::CallSite,
                        unit.language,
                        &callee,
                        &callee,
                        "Call",
                        current_fn_node,
                        span,
                        trimmed,
                    );
                    if let Some(n) = edb.nodes.get_mut(call_node as usize) {
                        n.active_guards = active_guards.clone();
                        n.sanitizer_domains = san_syms.clone();
                    }
                    let arg_nodes = link_call_args(&args, &var_env, call_node, &mut edb, unit.language, current_fn_node, span, &active_guards);
                    // Only connect call_node -> lhs_node directly for non-local/builtin calls;
                    // resolved user functions get matched ReturnToCall edges in Pass 2!
                    pending_calls.push(PendingCall {
                        call_node_id: call_node,
                        call_site_id: cs_id,
                        callee_name: callee,
                        arg_nodes,
                        lhs_node: Some(lhs_node),
                        enclosing_fn: current_fn_node,
                    });
                } else {
                    // Pure expression / string formatting / concatenation DefUse
                    for tok in extract_identifiers(rhs) {
                        if let Some(&src_id) = var_env.get(&tok) {
                            edb.add_edge(
                                src_id,
                                lhs_node,
                                EdgeKind::DefUse,
                                "",
                                0,
                                "",
                                SemanticTier::TierAPureRust,
                            );
                        }
                    }
                }

                if let Some(prev) = prev_cfg_node {
                    edb.add_edge(
                        prev,
                        lhs_node,
                        EdgeKind::CfgNext,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
                prev_cfg_node = Some(lhs_node);
                var_env.insert(lhs_no_type.to_owned(), lhs_node);
                if unit.language != Language::Python {
                    brace_depth += trimmed.chars().filter(|&c| c == '{').count();
                }
                continue;
            }

            // Standalone call statement (sink or side-effect call)
            if let Some((callee, args)) = parse_call_expr(trimmed.trim_end_matches(';')) {
                let cs_id = next_call_site_id;
                next_call_site_id = next_call_site_id.saturating_add(1);
                let call_node = edb.add_node(
                    NodeKind::CallSite,
                    unit.language,
                    &callee,
                    &callee,
                    "Call",
                    current_fn_node,
                    span,
                    trimmed,
                );
                if let Some(n) = edb.nodes.get_mut(call_node as usize) {
                    n.active_guards = active_guards.clone();
                    n.sanitizer_domains = san_syms.clone();
                }
                let arg_nodes = link_call_args(&args, &var_env, call_node, &mut edb, unit.language, current_fn_node, span, &active_guards);
                if let Some(prev) = prev_cfg_node {
                    edb.add_edge(
                        prev,
                        call_node,
                        EdgeKind::CfgNext,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
                prev_cfg_node = Some(call_node);
                pending_calls.push(PendingCall {
                    call_node_id: call_node,
                    call_site_id: cs_id,
                    callee_name: callee,
                    arg_nodes,
                    lhs_node: None,
                    enclosing_fn: current_fn_node,
                });
            }

            if unit.language != Language::Python {
                brace_depth += trimmed.chars().filter(|&c| c == '{').count();
            }
        }

        if let Some(last_idx) = current_fn_idx {
            let digest = sha256_hex(current_fn_lines.join("\n").as_bytes());
            if let Some(fm) = edb.functions.get_mut(last_idx) {
                fm.body_digest = digest;
            }
        }
    }

/// Recognizes standard-library and well-known external framework receiver/module qualifiers
/// so calls like `Vec::new()`, `Command::new()`, `BTreeSet::new()`, `Math.random()`, `JSON.parse()`
/// are NEVER mis-linked to unrelated repository functions sharing the bare method name (`new`, `get`, `parse`).
fn is_external_stdlib_qualifier(callee_name: &str) -> bool {
    let head = callee_name
        .split("::")
        .next()
        .unwrap_or(callee_name)
        .split('.')
        .next()
        .unwrap_or(callee_name);
    if callee_name.contains("::")
        && matches!(
            head,
            "std"
                | "core"
                | "alloc"
                | "Vec"
                | "String"
                | "BTreeMap"
                | "BTreeSet"
                | "HashMap"
                | "HashSet"
                | "VecDeque"
                | "Arc"
                | "Rc"
                | "Box"
                | "Cell"
                | "RefCell"
                | "Mutex"
                | "RwLock"
                | "OnceLock"
                | "LazyLock"
                | "Cow"
                | "Path"
                | "PathBuf"
                | "Command"
                | "File"
                | "OpenOptions"
                | "Instant"
                | "Duration"
                | "SystemTime"
                | "Regex"
                | "Router"
                | "Sse"
                | "HeaderMap"
                | "HeaderValue"
                | "StatusCode"
                | "HttpConnector"
                | "TokioExecutor"
                | "Client"
                | "Builder"
                | "fs"
                | "io"
                | "env"
                | "fmt"
                | "mem"
                | "ptr"
                | "slice"
                | "str"
                | "thread"
                | "sync"
                | "time"
                | "net"
                | "process"
                | "serde_json"
                | "tokio"
                | "axum"
                | "hyper"
                | "reqwest"
                | "sqlx"
                | "syn"
                | "chrono"
                | "uuid"
        )
    {
        return true;
    }
    if callee_name.contains('.')
        && matches!(
            head,
            "Math"
                | "Object"
                | "Array"
                | "JSON"
                | "Promise"
                | "Date"
                | "RegExp"
                | "Number"
                | "String"
                | "Boolean"
                | "Symbol"
                | "Reflect"
                | "Intl"
                | "URL"
                | "URLSearchParams"
                | "Map"
                | "Set"
                | "WeakMap"
                | "WeakSet"
                | "console"
                | "document"
                | "window"
                | "navigator"
                | "location"
                | "localStorage"
                | "sessionStorage"
                | "crypto"
                | "process"
                | "Buffer"
                | "os"
                | "sys"
                | "re"
                | "json"
                | "subprocess"
                | "hashlib"
                | "hmac"
                | "secrets"
                | "random"
                | "pathlib"
                | "shutil"
                | "urllib"
                | "http"
                | "fmt"
                | "exec"
                | "filepath"
                | "strings"
                | "strconv"
                | "Files"
                | "Paths"
                | "Arrays"
                | "Collections"
                | "Objects"
                | "System"
                | "Runtime"
        )
    {
        return true;
    }
    false
}

fn is_ubiquitous_trait_or_accessor_method(bare: &str) -> bool {
    matches!(
        bare,
        "len"
            | "is_empty"
            | "as_str"
            | "as_bytes"
            | "as_ref"
            | "clone"
            | "to_string"
            | "to_owned"
            | "default"
            | "fmt"
            | "eq"
            | "cmp"
            | "hash"
            | "iter"
            | "into_iter"
            | "push"
            | "pop"
            | "clear"
            | "count"
            | "estimated_bytes"
            | "prefersReducedMotion"
            | "get"
            | "set"
            | "index"
            | "keys"
            | "values"
            | "items"
            | "String"
            | "Name"
            | "Error"
            | "Close"
            | "Write"
            | "Read"
            | "Reset"
            | "Next"
            | "Header"
            | "Status"
            | "Bind"
            | "Render"
            | "JSON"
            | "Copy"
            | "Abort"
    )
}

fn dir_of_path(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

    // Pass 2: Visibility-Aware & CHA/Import-Scoped Cross-File Call Resolution (`ArgToParam` & `ReturnToCall`).
    let mut unit_content_by_path: BTreeMap<&str, &str> = BTreeMap::new();
    let mut file_impl_interfaces: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for u in units {
        unit_content_by_path.insert(u.path.as_str(), u.content.as_str());
        if matches!(u.language, Language::Java | Language::CSharp | Language::TypeScript)
            && u.content.contains("implements ")
        {
            let mut ifaces = Vec::new();
            for seg in u.content.split("implements ").skip(1) {
                let clause = seg.split(['{', ';']).next().unwrap_or(seg);
                for part in clause.split(',') {
                    let iface: String = part
                        .trim_start()
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect();
                    if !iface.is_empty() && !ifaces.contains(&iface) {
                        ifaces.push(iface);
                    }
                }
            }
            if !ifaces.is_empty() {
                file_impl_interfaces.insert(u.path.as_str(), ifaces);
            }
        }
    }
    let fn_is_private: Vec<bool> = edb
        .functions
        .iter()
        .map(|fm| {
            edb.nodes.get(fm.fn_node_id as usize).is_some_and(|n| {
                let s = edb.sym(n.code_snippet).trim_start();
                s.starts_with("private ") || s.contains(" private ")
            })
        })
        .collect();
    let fn_file_stem: Vec<String> = edb
        .functions
        .iter()
        .map(|fm| {
            let p = edb.sym(fm.file_id);
            let fname = p.rsplit('/').next().unwrap_or(p);
            fname.split('.').next().unwrap_or(fname).to_owned()
        })
        .collect();

    for pc in pending_calls {
        let bare = pc
            .callee_name
            .rsplit(['.', ':'])
            .next()
            .unwrap_or(&pc.callee_name)
            .to_owned();

        let (caller_file_id, caller_lang) = edb
            .nodes
            .get(pc.call_node_id as usize)
            .map(|n| (Some(n.span.file_id), Some(n.language)))
            .unwrap_or((None, None));
        let caller_path = caller_file_id.map_or("", |fid| edb.sym(fid));
        let caller_dir = dir_of_path(caller_path).to_owned();
        let caller_src = unit_content_by_path.get(caller_path).copied().unwrap_or("");

        let mut matched_indices: Vec<usize> = if let Some(&q_idx) = fn_by_qual.get(&pc.callee_name) {
            vec![q_idx]
        } else if is_external_stdlib_qualifier(&pc.callee_name)
            || (is_ubiquitous_trait_or_accessor_method(&bare)
                && fn_by_bare.get(&bare).is_some_and(|l| l.len() > 4))
        {
            Vec::new()
        } else if pc.callee_name.contains("::") {
            let suffix = format!("::{}", pc.callee_name);
            let mut qual_hits: Vec<usize> = fn_by_qual
                .iter()
                .filter(|(k, _)| k.as_str() == pc.callee_name.as_str() || k.ends_with(&suffix))
                .map(|(_, &idx)| idx)
                .collect();
            if qual_hits.is_empty() && (pc.callee_name.starts_with("self::") || pc.callee_name.starts_with("Self::")) {
                if let Some(list) = fn_by_bare.get(&bare) {
                    qual_hits = list
                        .iter()
                        .copied()
                        .filter(|&fi| {
                            edb.functions.get(fi).is_some_and(|fm| {
                                Some(fm.file_id) == caller_file_id && Some(fm.language) == caller_lang
                            })
                        })
                        .collect();
                }
            }
            qual_hits
        } else if let Some(list) = fn_by_bare.get(&bare) {
            let same_lang: Vec<usize> = list
                .iter()
                .copied()
                .filter(|&fi| {
                    edb.functions
                        .get(fi)
                        .is_some_and(|fm| caller_lang.is_none_or(|l| fm.language == l))
                })
                .collect();
            let same_file: Vec<usize> = same_lang
                .iter()
                .copied()
                .filter(|&fi| {
                    edb.functions
                        .get(fi)
                        .is_some_and(|fm| Some(fm.file_id) == caller_file_id)
                })
                .collect();
            let is_cross_file_only = same_file.is_empty();
            let scoped = if !same_file.is_empty() {
                same_file
            } else {
                let visible_other: Vec<usize> = same_lang
                    .iter()
                    .copied()
                    .filter(|&fi| !fn_is_private.get(fi).copied().unwrap_or(false))
                    .collect();
                let cha_or_imported: Vec<usize> = if !caller_src.is_empty() {
                    visible_other
                        .iter()
                        .copied()
                        .filter(|&fi| {
                            let stem = fn_file_stem.get(fi).map_or("", String::as_str);
                            let direct_ref = !stem.is_empty() && caller_src.contains(stem);
                            let iface_ref = edb
                                .functions
                                .get(fi)
                                .and_then(|fm| file_impl_interfaces.get(edb.sym(fm.file_id)))
                                .is_some_and(|ifaces| {
                                    ifaces.iter().any(|ifc| caller_src.contains(ifc.as_str()))
                                });
                            direct_ref || iface_ref
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                if !cha_or_imported.is_empty() {
                    cha_or_imported
                } else {
                    let same_dir: Vec<usize> = visible_other
                        .iter()
                        .copied()
                        .filter(|&fi| {
                            edb.functions.get(fi).is_some_and(|fm| {
                                !caller_dir.is_empty() && dir_of_path(edb.sym(fm.file_id)) == caller_dir
                            })
                        })
                        .collect();
                    if !same_dir.is_empty() {
                        same_dir
                    } else {
                        visible_other
                    }
                }
            };
            let arity = pc.arg_nodes.len();
            let static_lang = matches!(
                caller_lang,
                Some(Language::Java | Language::CSharp | Language::Go | Language::Rust | Language::CCpp)
            );
            let arity_filtered: Vec<usize> = scoped
                .iter()
                .copied()
                .filter(|&fi| {
                    edb.functions.get(fi).is_some_and(|fm| {
                        let p = fm.param_node_ids.len();
                        p == arity || (pc.callee_name.contains('.') && p + 1 == arity)
                    })
                })
                .collect();
            if !arity_filtered.is_empty() {
                arity_filtered
            } else if is_cross_file_only && static_lang {
                Vec::new()
            } else {
                scoped
            }
        } else {
            Vec::new()
        };

        // Filter out self-recursive sink-name clashes only if arity mismatches drastically (optional guard).
        matched_indices.retain(|&fi| {
            edb.functions
                .get(fi)
                .is_some_and(|fm| fm.fn_node_id != pc.enclosing_fn || pc.callee_name == bare)
        });

        if matched_indices.is_empty() {
            // Builtin / external / framework call or sink: connect arguments directly into `call_node`!
            for &arg_node in &pc.arg_nodes {
                edb.add_edge(
                    arg_node,
                    pc.call_node_id,
                    EdgeKind::DefUse,
                    "",
                    pc.call_site_id,
                    "",
                    SemanticTier::TierAPureRust,
                );
            }
            if let Some(lhs) = pc.lhs_node {
                if lhs != pc.call_node_id {
                    edb.add_edge(
                        pc.call_node_id,
                        lhs,
                        EdgeKind::DefUse,
                        "",
                        pc.call_site_id,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
            }
            continue;
        }

        if matched_indices.len() > 4 {
            edb.add_coverage_limit(
                "frontend.ambiguous_dispatch",
                format!(
                    "call '{}' matched {} candidate functions; bounded to first 4",
                    pc.callee_name,
                    matched_indices.len()
                ),
            );
        }

        for &fn_idx in matched_indices.iter().take(4) {
            let (fn_node_id, params, returns) = {
                let Some(fm) = edb.functions.get(fn_idx) else {
                    continue;
                };
                (
                    fm.fn_node_id,
                    fm.param_node_ids.clone(),
                    fm.return_node_ids.clone(),
                )
            };
            edb.add_edge(
                pc.enclosing_fn,
                fn_node_id,
                EdgeKind::Call,
                "",
                pc.call_site_id,
                "",
                SemanticTier::TierAPureRust,
            );
            for (arg_node, param_node) in pc.arg_nodes.iter().zip(params.iter()) {
                edb.add_edge(
                    *arg_node,
                    *param_node,
                    EdgeKind::ArgToParam,
                    "",
                    pc.call_site_id,
                    "",
                    SemanticTier::TierAPureRust,
                );
            }
            if let Some(lhs) = pc.lhs_node {
                for ret_node in returns {
                    edb.add_edge(
                        ret_node,
                        lhs,
                        EdgeKind::ReturnToCall,
                        "",
                        pc.call_site_id,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
            }
        }
    }

    // Pass 3: IaC / CI Workflow extraction + Cross-Boundary links to repository scripts.
    for unit in units {
        if unit.language == Language::IaCWorkflow {
            let file_id = edb.intern(&unit.path);
            extract_workflow_yaml(unit, file_id, &mut edb, &script_entry_nodes);
            let low_p = unit.path.to_ascii_lowercase();
            if low_p.ends_with(".tf")
                || low_p.ends_with(".hcl")
                || low_p.ends_with(".sql")
                || low_p.ends_with(".sh")
                || low_p.ends_with(".bash")
                || low_p.ends_with("dockerfile")
                || low_p.contains("dockerfile.")
            {
                let _ = crate::structured_polyglot_ast::extract_structured_polyglot_unit(&unit.path, &unit.content, Language::IaCWorkflow, &mut edb);
            }
        }
    }

    let _sym_stats = crate::symbol_resolver::resolve_imports_and_receiver_types(units, &mut edb);
    crate::adversarial_scanner::scan_units_into_edb(units, &mut edb);
    crate::python_chain_scanner::scan_python_app_chains(units, &mut edb);
    const MAX_EDB_FILE_SOURCE_BYTES: usize = 2 * 1024 * 1024;
    const MAX_EDB_TOTAL_SOURCE_BYTES: usize = 128 * 1024 * 1024;
    let mut total_source_bytes: usize = 0;
    let mut file_sources_cap_reached = false;
    for unit in units {
        if total_source_bytes >= MAX_EDB_TOTAL_SOURCE_BYTES {
            file_sources_cap_reached = true;
            break;
        }
        let fid = edb.intern(&unit.path);
        let remaining = MAX_EDB_TOTAL_SOURCE_BYTES.saturating_sub(total_source_bytes);
        let cap = MAX_EDB_FILE_SOURCE_BYTES.min(remaining);
        let stored = if unit.content.len() > cap {
            file_sources_cap_reached = true;
            let mut cut = cap;
            while cut > 0 && !unit.content.is_char_boundary(cut) {
                cut -= 1;
            }
            unit.content[..cut].to_owned()
        } else {
            unit.content.clone()
        };
        total_source_bytes = total_source_bytes.saturating_add(stored.len());
        edb.file_sources.insert(fid, stored);
    }
    if file_sources_cap_reached {
        let _ = edb.intern("edb.file_sources_truncated");
    }
    edb.finalize();
    edb
}

#[allow(clippy::too_many_arguments)]
fn link_call_args(
    args: &[String],
    var_env: &BTreeMap<String, u32>,
    call_node: u32,
    edb: &mut CodeEdb,
    lang: Language,
    enclosing_fn: u32,
    span: SourceSpan,
    active_guards: &[SymId],
) -> Vec<u32> {
    let mut arg_nodes = Vec::with_capacity(args.len());
    for (idx, arg) in args.iter().enumerate() {
        let a_trimmed = arg.trim();
        // Direct field load argument `foo(obj.field)`
        if !a_trimmed.contains('(') && a_trimmed.contains('.') {
            if let Some((base_obj, field_name)) = a_trimmed.rsplit_once('.') {
                if let Some(&obj_id) = var_env.get(base_obj.trim()) {
                    let fa_node = edb.add_node(
                        NodeKind::FieldAccess,
                        lang,
                        a_trimmed,
                        a_trimmed,
                        "FieldAccess",
                        enclosing_fn,
                        span,
                        a_trimmed,
                    );
                    if let Some(n) = edb.nodes.get_mut(fa_node as usize) {
                        n.active_guards = active_guards.to_vec();
                    }
                    edb.add_edge(
                        obj_id,
                        fa_node,
                        EdgeKind::FieldLoad,
                        field_name.trim(),
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                    edb.add_edge(
                        fa_node,
                        call_node,
                        EdgeKind::DefUse,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                    arg_nodes.push(fa_node);
                    continue;
                }
            }
        }

        if let Some(&direct_var) = var_env.get(a_trimmed) {
            edb.add_edge(
                direct_var,
                call_node,
                EdgeKind::DefUse,
                "",
                0,
                "",
                SemanticTier::TierAPureRust,
            );
            arg_nodes.push(direct_var);
        } else {
            let expr_node = edb.add_node(
                NodeKind::Expr,
                lang,
                &format!("arg{idx}"),
                a_trimmed,
                "Expr",
                enclosing_fn,
                span,
                a_trimmed,
            );
            if let Some(n) = edb.nodes.get_mut(expr_node as usize) {
                n.active_guards = active_guards.to_vec();
            }
            for tok in extract_identifiers(a_trimmed) {
                if let Some(&src_id) = var_env.get(&tok) {
                    edb.add_edge(
                        src_id,
                        expr_node,
                        EdgeKind::DefUse,
                        "",
                        0,
                        "",
                        SemanticTier::TierAPureRust,
                    );
                }
            }
            edb.add_edge(
                expr_node,
                call_node,
                EdgeKind::DefUse,
                "",
                0,
                "",
                SemanticTier::TierAPureRust,
            );
            arg_nodes.push(expr_node);
        }
    }
    arg_nodes
}

#[cfg(test)]
mod lpt_determinism_tests {
    use super::*;

    #[test]
    fn lpt_multicore_extraction_is_deterministic_with_empty_sym0() {
        let mut units = Vec::new();
        for i in 0..20_usize {
            units.push(SourceUnit {
                path: format!("mod_{i:02}.py"),
                language: Language::Python,
                content: format!(
                    "def fn_{i}(x):\n    y = x\n    return y\n"
                ),
            });
        }
        let edb_a = extract_units_to_edb(&units);
        let edb_b = extract_units_to_edb(&units);
        assert_eq!(edb_a.interner.resolve(SymId(0)), "");
        assert_eq!(edb_a.nodes.len(), edb_b.nodes.len());
        assert_eq!(edb_a.edges.len(), edb_b.edges.len());
        assert_eq!(edb_a.edb_digest, edb_b.edb_digest);
    }
}
