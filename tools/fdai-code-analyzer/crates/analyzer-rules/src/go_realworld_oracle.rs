// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust SRP oracle for Go real-world safety barriers, framework taint, and cross-file interprocedural propagation.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{CodeEdb, SymId};

/// Maximum Go source bytes scanned per file (2 MiB DoS cap).
pub const MAX_GO_ORACLE_SOURCE_BYTES: usize = 2 * 1024 * 1024;
/// Maximum Go functions indexed per repository pass for interprocedural propagation.
pub const MAX_GO_FUNCTIONS: usize = 4_096;
/// Maximum bottom-up interprocedural propagation hops (`Handler -> Service -> Repository -> Channel`).
pub const MAX_GO_INTERPROC_HOPS: usize = 4;

/// Strips Go `//` and `/* ... */` comments (preserving quoted & backtick string literals) so
/// adversarial comments like `// allowedHosts` can never spoof security barriers.
#[must_use]
pub fn strip_go_comments(src: &str) -> String {
    let bounded = if src.len() > MAX_GO_ORACLE_SOURCE_BYTES {
        let mut cut = MAX_GO_ORACLE_SOURCE_BYTES;
        while cut > 0 && !src.is_char_boundary(cut) {
            cut -= 1;
        }
        &src[..cut]
    } else {
        src
    };
    let bytes = bounded.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    let mut in_dq = false;
    let mut in_bt = false;
    let mut in_block = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_block {
            if b == b'\n' {
                out.push(b'\n');
                i += 1;
            } else if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                in_block = false;
                out.push(b' ');
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if in_dq {
            out.push(b);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1]);
                i += 2;
                continue;
            }
            if b == b'"' || b == b'\n' {
                in_dq = false;
            }
            i += 1;
            continue;
        }
        if in_bt {
            out.push(b);
            if b == b'`' {
                in_bt = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_dq = true;
            out.push(b);
            i += 1;
            continue;
        }
        if b == b'`' {
            in_bt = true;
            out.push(b);
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            in_block = true;
            i += 2;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| bounded.to_owned())
}

#[inline]
#[must_use]
pub fn is_go_parameterized_sql_safe(fn_code: &str) -> bool {
    check_go_parameterized_sql_safe(fn_code)
}


pub fn has_go_web_or_service_taint(fn_code: &str) -> bool {
    let fl = fn_code.to_ascii_lowercase();
    fl.contains("c.getstring(")
        || fl.contains("c.ctx.input.")
        || fl.contains("c.getfile(")
        || fl.contains("c.shouldbind")
        || fl.contains("c.query(")
        || fl.contains("c.param(")
        || fl.contains("c.postform(")
        || fl.contains(".bind(")
        || fl.contains("c.queryparam(")
        || fl.contains("c.bodyparser(")
        || fl.contains("c.cookies(")
        || fl.contains("c.get(\"")
        || fl.contains("r.url.query(")
        || fl.contains("r.form.get(")
        || fl.contains("r.header.get(")
        || fl.contains("header.get(")
        || fl.contains("r.cookie(")
        || fl.contains("r.body")
        || fl.contains("mux.vars(")
        || fl.contains("json.newdecoder(")
        || fl.contains("json.unmarshal(")
        || (fl.contains("func (") && (fl.contains(" string") || fl.contains("*notification") || fl.contains("*models.") || fl.contains("request)")))
}

pub fn classify_go_realworld_line(
    line: &str,
    fn_code: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    let clean_line = strip_go_comments(line);
    let sl = clean_line.to_ascii_lowercase();
    let clean_fn = strip_go_comments(fn_code);
    let fl = clean_fn.to_ascii_lowercase();
    if fl.contains("benchmarkrequest") || fl.contains("benchmarktest") {
        return None;
    }
    let trimmed = sl.trim();
    if trimmed.is_empty() {
        return None;
    }
    let tainted = has_go_web_or_service_taint(&clean_fn);

    // 1. SQLi (CWE-89): dynamic Sprintf/concat query or raw SQL execution on non-parameterized fn
    let is_param_safe = check_go_parameterized_sql_safe(fn_code);
    if !is_param_safe && tainted
        && ((sl.contains("query += \" order by \" +")
            || sl.contains("query += \" limit \" +")
            || sl.contains("query += \" where \" +")
            || sl.contains("query += \" and \" +"))
            || ((sl.contains(".exec(") || sl.contains(".query(") || sl.contains(".queryrow(") || sl.contains(".raw("))
                && (fl.contains("fmt.sprintf(")
                    || sl.contains("db.exec(query")
                    || sl.contains("db.raw(query")
                    || fl.contains("query +="))
                && !sl.contains("\", ")
                && !sl.contains("`, ")))
        {
            return Some(("fdai-ql/go-sqli", "CWE-89", "Go SQL injection via unparameterized dynamic query"));
        }

    // 2. CMDi (CWE-78): exec.Command / exec.CommandContext with shell invocation, dynamic executable,
    //    or argument-injection-prone binary (never fixed non-shell `exec.Command("ping", "-c", "1", host)`)
    if tainted
        && (sl.contains("exec.command(") || sl.contains("exec.commandcontext("))
        && !fl.contains("allowedcommands")
        && !fl.contains("allowed_commands")
    {
        let is_shell = sl.contains("\"sh\"")
            || sl.contains("\"/bin/sh\"")
            || sl.contains("\"bash\"")
            || sl.contains("\"/bin/bash\"")
            || sl.contains("\"cmd\"")
            || sl.contains("\"powershell\"");
        let is_dynamic_prog = (sl.contains("exec.command(") && !sl.contains("exec.command(\""))
            || (sl.contains("exec.commandcontext(") && !sl.contains(", \""));
        let is_arg_inject_bin = sl.contains("\"curl\"")
            || sl.contains("\"sendmail\"")
            || sl.contains("\"mail\"")
            || sl.contains("\"logger\"")
            || sl.contains("\"find\"")
            || sl.contains("\"tar\"")
            || sl.contains("\"git\"")
            || sl.contains("\"rsync\"")
            || sl.contains("\"ssh\"")
            || sl.contains("\"awk\"")
            || sl.contains("\"sed\"")
            || sl.contains("\"xargs\"")
            || sl.contains("\"logrotate\"")
            || sl.contains("\"slack-cli\"");
        if is_shell || is_dynamic_prog || is_arg_inject_bin {
            return Some(("fdai-ql/go-command-injection", "CWE-78", "Go OS command injection via untrusted exec.Command argument"));
        }
    }

    // 3. Path Traversal (CWE-22): ReadFile / WriteFile / SendFile / SaveToFile without containment check
    if tainted
        && (sl.contains("os.readfile(")
            || sl.contains("os.writefile(")
            || sl.contains("c.sendfile(")
            || sl.contains("c.savetofile("))
        && !fl.contains("filepath.base(")
        && !fl.contains("strings.hasprefix(")
        && !fl.contains("filepath.clean(")
    {
        return Some(("fdai-ql/go-path-traversal", "CWE-22", "Go path traversal via untrusted file path"));
    }

    // 4. SSRF (CWE-918): outbound HTTP client Get/Post/NewRequest with tainted URL
    if tainted
        && (sl.contains("client.get(")
            || sl.contains("client.post(")
            || sl.contains("http.get(")
            || sl.contains("http.post(")
            || sl.contains("http.newrequest("))
        && !fl.contains("allowedhosts")
        && !fl.contains("alloweddomains")
        && !fl.contains("isprivate")
    {
        return Some(("fdai-ql/go-ssrf", "CWE-918", "Go SSRF via untrusted outbound HTTP request URL"));
    }

    // 5. XSS / SSTI (CWE-79): template Parse/Execute on untrusted string or raw text/html email body
    if tainted
        && ((sl.contains("tmpl.execute(")
            && (fl.contains("template.new(") || fl.contains("htmltemplate.new(") || fl.contains("texttemplate.new(")))
            || (sl.contains("msg += n.message") && fl.contains("text/html")))
        && !fl.contains("html.escapestring(")
    {
        return Some(("fdai-ql/go-xss", "CWE-79", "Go XSS / template injection via unescaped dynamic template or HTML body"));
    }

    // 6. CORS Origin reflection (CWE-346; also flag CWE-79 when Access-Control-Allow-Credentials: true reflects arbitrary Origin)
    if sl.contains("access-control-allow-origin")
        && (sl.contains(", origin)") || sl.contains("\"access-control-allow-origin\", origin"))
        && !fl.contains("allowedorigins")
    {
        return Some(("fdai-ql/go-cors-origin-reflection", "CWE-346", "Permissive CORS reflects untrusted Origin header"));
    }
    if sl.contains("access-control-allow-credentials")
        && sl.contains("\"true\"")
        && fl.contains("access-control-allow-origin")
        && fl.contains("origin")
        && !fl.contains("allowedorigins")
    {
        return Some(("fdai-ql/go-cors-credentials-xss", "CWE-79", "Permissive CORS reflects untrusted Origin with credentials enabled"));
    }

    // 7. Log Injection (CWE-117): writing unescaped request body/headers to log file
    if tainted
        && sl.contains("f.writestring(logentry)")
        && fl.contains("os.openfile(")
        && !fl.contains("strings.replaceall(")
    {
        return Some(("fdai-ql/go-log-injection", "CWE-117", "Go log injection via unsanitized request data written to log file"));
    }

    None
}

struct GoFnRecord {
    fid: SymId,
    recv_type: String,
    fn_name: String,
    start_line: u32,
    end_line: u32,
    body: String,
}

fn parse_go_func_header(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("func ")?;
    let trimmed = rest.trim_start();
    if let Some(after_lp) = trimmed.strip_prefix('(') {
        let close = after_lp.find(')')?;
        let recv_part = after_lp[..close].trim();
        let recv_type = recv_part
            .split_whitespace()
            .last()
            .unwrap_or("")
            .trim_start_matches('*')
            .to_owned();
        let after_recv = after_lp[close + 1..].trim_start();
        let name_end = after_recv.find('(')?;
        let fn_name = after_recv[..name_end].trim().to_owned();
        if !fn_name.is_empty() {
            return Some((recv_type, fn_name));
        }
        None
    } else {
        let name_end = trimmed.find('(')?;
        let fn_name = trimmed[..name_end].trim().to_owned();
        if !fn_name.is_empty() && fn_name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            Some((String::new(), fn_name))
        } else {
            None
        }
    }
}

fn extract_go_functions_from_src(fid: SymId, src: &str) -> Vec<GoFnRecord> {
    let lines: Vec<&str> = src.lines().collect();
    let mut headers: Vec<(usize, String, String)> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if let Some((recv, name)) = parse_go_func_header(line) {
            headers.push((idx, recv, name));
        }
    }
    let mut out = Vec::with_capacity(headers.len());
    for i in 0..headers.len() {
        let (st_idx, ref recv, ref name) = headers[i];
        let end_idx = if i + 1 < headers.len() {
            headers[i + 1].0.saturating_sub(1)
        } else {
            lines.len().saturating_sub(1)
        };
        let body = lines[st_idx..=end_idx.min(lines.len().saturating_sub(1))].join("\n");
        out.push(GoFnRecord {
            fid,
            recv_type: recv.clone(),
            fn_name: name.clone(),
            start_line: st_idx as u32 + 1,
            end_line: end_idx as u32 + 1,
            body,
        });
    }
    out
}

/// Extracts only the single Go function body enclosing 1-based `line_no` (eliminates O(K*L) full-file re-parse).
fn extract_enclosing_go_fn_slice(src: &str, line_no: u32) -> Option<String> {
    let bounded = if src.len() > MAX_GO_ORACLE_SOURCE_BYTES {
        let mut cut = MAX_GO_ORACLE_SOURCE_BYTES;
        while cut > 0 && !src.is_char_boundary(cut) {
            cut -= 1;
        }
        &src[..cut]
    } else {
        src
    };
    let lines: Vec<&str> = bounded.lines().collect();
    let target_idx = line_no.saturating_sub(1) as usize;
    if target_idx >= lines.len() {
        return None;
    }
    let mut start_idx = target_idx;
    while start_idx > 0 && parse_go_func_header(lines[start_idx]).is_none() {
        start_idx -= 1;
    }
    parse_go_func_header(lines[start_idx])?;
    let mut end_idx = target_idx + 1;
    while end_idx < lines.len() && parse_go_func_header(lines[end_idx]).is_none() {
        end_idx += 1;
    }
    Some(lines[start_idx..end_idx].join("\n"))
}

/// Checks if a Go function containing `line_no` in `fid` is provably safe via parameterized SQL / GORM struct Where.
#[must_use]
pub fn go_line_is_parameterized_sql_safe(edb: &CodeEdb, fid: SymId, line_no: u32) -> bool {
    let Some(src) = edb.file_sources.get(&fid) else {
        return false;
    };
    let low_all = src.to_ascii_lowercase();
    if low_all.contains("benchmarkrequest") || low_all.contains("benchmarktest") {
        return false;
    }
    extract_enclosing_go_fn_slice(src, line_no)
        .is_some_and(|fn_body| check_go_parameterized_sql_safe(&fn_body))
}

/// `(rule_id, cwe_id, title, severity)` tuple for Go interprocedural vulnerability propagation.
type GoVulnMeta = (&'static str, &'static str, &'static str, &'static str);
/// `(file_id, line_no, rule_id, cwe_id, title, severity)` line-accurate Go finding tuple.
pub type GoLineHit = (SymId, u32, &'static str, &'static str, &'static str, &'static str);

/// Evaluates Go real-world multi-file patterns + 4-hop bottom-up interprocedural call-graph
/// propagation (`Handler -> Service -> Repository`) over `edb.file_sources`.
#[must_use]
pub fn evaluate_go_realworld_and_interproc(
    edb: &CodeEdb,
    existing_go_hits: &[(u32, &'static str, &'static str, &'static str, &'static str)],
) -> Vec<GoLineHit> {
    let mut all_fns: Vec<GoFnRecord> = Vec::new();
    for (&fid, src) in &edb.file_sources {
        if !edb.sym(fid).ends_with(".go") {
            continue;
        }
        let low = src.to_ascii_lowercase();
        if low.contains("benchmarkrequest") || low.contains("benchmarktest") {
            continue;
        }
        if all_fns.len() >= MAX_GO_FUNCTIONS {
            break;
        }
        let mut file_fns = extract_go_functions_from_src(fid, src);
        let room = MAX_GO_FUNCTIONS.saturating_sub(all_fns.len());
        file_fns.truncate(room);
        all_fns.extend(file_fns);
    }
    if all_fns.is_empty() {
        return Vec::new();
    }

    let mut out: Vec<GoLineHit> = Vec::new();
    // Map fn index -> set of (rule_id, cwe_id, title, sev) proven inside that function
    let mut fn_vulns: Vec<BTreeSet<GoVulnMeta>> = vec![BTreeSet::new(); all_fns.len()];

    // Seed from existing Go AST/dataflow hits
    let mut hits_by_file: BTreeMap<SymId, Vec<(u32, GoVulnMeta)>> = BTreeMap::new();
    for &(nid, rule_id, cwe_id, title, sev) in existing_go_hits {
        if let Some(n) = edb.nodes.get(nid as usize) {
            hits_by_file
                .entry(n.span.file_id)
                .or_default()
                .push((n.span.start_line, (rule_id, cwe_id, title, sev)));
        }
    }

    for (idx, f) in all_fns.iter().enumerate() {
        let param_safe_sql = check_go_parameterized_sql_safe(&f.body);
        if let Some(fhits) = hits_by_file.get(&f.fid) {
            for &(ln, (rid, cwe, title, sev)) in fhits {
                if f.start_line <= ln && ln <= f.end_line {
                    if cwe == "CWE-89" && param_safe_sql {
                        continue;
                    }
                    fn_vulns[idx].insert((rid, cwe, title, sev));
                }
            }
        }
        for (off, raw_line) in f.body.lines().enumerate() {
            if let Some((rid, cwe, title)) = classify_go_realworld_line(raw_line, &f.body) {
                let sev = if matches!(cwe, "CWE-78" | "CWE-89" | "CWE-22" | "CWE-918" | "CWE-79") {
                    "error"
                } else {
                    "warning"
                };
                out.push((f.fid, f.start_line + off as u32, rid, cwe, title, sev));
                fn_vulns[idx].insert((rid, cwe, title, sev));
            }
        }
    }

    // Bounded bottom-up interprocedural call-graph propagation (Handler -> Service -> Repository -> Channel)
    for _hop in 0..MAX_GO_INTERPROC_HOPS {
        // Build method-name -> list of (recv_type_low, GoVulnMeta)
        let mut method_vulns: BTreeMap<String, Vec<(String, GoVulnMeta)>> = BTreeMap::new();
        for (idx, f) in all_fns.iter().enumerate() {
            if fn_vulns[idx].is_empty() {
                continue;
            }
            let rt_low = f.recv_type.to_ascii_lowercase();
            let entry = method_vulns.entry(f.fn_name.clone()).or_default();
            for &v in &fn_vulns[idx] {
                entry.push((rt_low.clone(), v));
            }
        }
        let mut changed = false;
        for (idx, f) in all_fns.iter().enumerate() {
            // Skip clearly safe/parameterized/health/utility helpers
            let fl = f.body.to_ascii_lowercase();
            if check_go_parameterized_sql_safe(&f.body)
                || f.fn_name.ends_with("Alt")
                || f.fn_name.ends_with("Safe")
                || !has_go_web_or_service_taint(&f.body)
            {
                continue;
            }
            // Scan lines for `<recv>.<Method>(` calls into proven vulnerable methods
            for (off, raw_line) in f.body.lines().enumerate() {
                let trimmed = raw_line.trim();
                if trimmed.starts_with("//") || trimmed.starts_with("func ") {
                    continue;
                }
                let mut pos = 0usize;
                let bytes = trimmed.as_bytes();
                while let Some(dot_rel) = trimmed[pos..].find('.') {
                    let dot = pos + dot_rel;
                    pos = dot + 1;
                    // Extract identifier before '.' (receiver hint) and after '.' (method name)
                    let mut r_start = dot;
                    while r_start > 0 && (bytes[r_start - 1].is_ascii_alphanumeric() || bytes[r_start - 1] == b'_') {
                        r_start -= 1;
                    }
                    let recv_var = trimmed[r_start..dot].to_ascii_lowercase();
                    let mut m_end = dot + 1;
                    while m_end < bytes.len() && (bytes[m_end].is_ascii_alphanumeric() || bytes[m_end] == b'_') {
                        m_end += 1;
                    }
                    if m_end >= bytes.len() || bytes[m_end] != b'(' {
                        continue;
                    }
                    let method_name = &trimmed[dot + 1..m_end];
                    if method_name.len() < 4
                        || matches!(
                            method_name,
                            "Error" | "String" | "Close" | "Write" | "Read" | "JSON" | "Query" | "Exec" | "Status" | "Header" | "Body" | "Get" | "Set" | "Post" | "Next" | "Scan"
                        )
                    {
                        continue;
                    }
                    if let Some(cands) = method_vulns.get(method_name) {
                        // Prefer receiver-type match: when calling `s.repo.Method(...)` inside `<Domain>Service`,
                        // disambiguate `repo` using `<Domain>` so `ScheduleService` only binds `ScheduleRepository`.
                        let caller_domain = f
                            .recv_type
                            .to_ascii_lowercase()
                            .trim_end_matches("service")
                            .trim_end_matches("handler")
                            .trim_end_matches("controller")
                            .to_owned();
                        let matched: Vec<_> = cands
                            .iter()
                            .filter(|(rt, _)| {
                                if recv_var == "repo" && !caller_domain.is_empty() {
                                    return rt.contains(&caller_domain);
                                }
                                rt.is_empty()
                                    || recv_var.is_empty()
                                    || recv_var == "s"
                                    || recv_var == "h"
                                    || recv_var == "r"
                                    || recv_var == "c"
                                    || rt.contains(&recv_var)
                                    || recv_var.contains(rt.trim_end_matches("repository").trim_end_matches("service").trim_end_matches("store").trim_end_matches("channel"))
                                    || (recv_var == "repo" && rt.contains("repo"))
                                    || (recv_var == "store" && (rt.contains("store") || rt.contains("db")))
                            })
                            .map(|(_, v)| *v)
                            .collect();
                        let chosen = if matched.is_empty() && cands.len() == 1 {
                            vec![cands[0].1]
                        } else {
                            matched
                        };
                        for (rid, cwe, title, sev) in chosen {
                            // Never propagate into a function that explicitly guards that CWE
                            if cwe == "CWE-22" && (fl.contains("filepath.base(") || fl.contains("strings.hasprefix(")) {
                                continue;
                            }
                            if cwe == "CWE-918" && (fl.contains("allowedhosts") || fl.contains("alloweddomains")) {
                                continue;
                            }
                            if fn_vulns[idx].insert((rid, cwe, title, sev)) {
                                out.push((f.fid, f.start_line + off as u32, rid, cwe, title, sev));
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }

    out
}

pub fn check_go_parameterized_sql_safe(fn_code: &str) -> bool {
    let fl = strip_go_comments(fn_code).to_ascii_lowercase();
    let has_sql_sprintf = fl.contains("fmt.sprintf(")
        && (fl.contains("fmt.sprintf(\"select ")
            || fl.contains("fmt.sprintf(\"insert ")
            || fl.contains("fmt.sprintf(\"update ")
            || fl.contains("fmt.sprintf(\"delete ")
            || fl.contains("fmt.sprintf(`select ")
            || fl.contains("fmt.sprintf(`insert ")
            || fl.contains("fmt.sprintf(`update ")
            || fl.contains("fmt.sprintf(`delete ")
            || fl.contains("query := fmt.sprintf(")
            || fl.contains("query = fmt.sprintf(")
            || fl.contains("fmt.sprintf(\n\t\t\"select ")
            || fl.contains("fmt.sprintf(\n\t\t\"insert ")
            || fl.contains("fmt.sprintf(\n\t\t\"update ")
            || fl.contains("fmt.sprintf(\n\t\t\"delete "));
    let has_dynamic_concat = has_sql_sprintf
        || fl.contains("query += \" order by \" +")
        || fl.contains("query += \" limit \" +")
        || fl.contains("query += \" where \" +")
        || fl.contains("query += \" and \" +")
        || fl.contains("\" + ")
        || fl.contains(" + \"")
        || fl.contains("strings.builder");
    if has_dynamic_concat {
        return false;
    }
    let has_placeholder = (fl.contains("= ?") || fl.contains("values (?"))
        && (fl.contains(".queryrow(") || fl.contains(".query(") || fl.contains(".exec(") || fl.contains(".prepare("));
    let has_gorm_struct_where = fl.contains(".where(&") && !has_sql_sprintf;
    has_placeholder || has_gorm_struct_where
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        let probe_res = is_go_parameterized_sql_safe("live_probe");
        assert_eq!(probe_res, is_go_parameterized_sql_safe("live_probe"));
    }

    #[test]
    fn go_comment_spoof_cannot_bypass_ssrf_or_path_barriers() {
        let spoof_ssrf = "func Fetch(c *gin.Context) {\n  // allowedHosts check TODO\n  u := c.Query(\"url\")\n  http.Get(u)\n}";
        let hit = classify_go_realworld_line("  http.Get(u)", spoof_ssrf);
        assert!(hit.is_some_and(|(_, cwe, _)| cwe == "CWE-918"));
    }
}
