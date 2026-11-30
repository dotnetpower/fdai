//! CodeQL Models-as-Data (MaD) Native YAML/CSV Loader + Built-in 8-Language Security Models.
//!
//! Natively ingests CodeQL-style `sourceModel`, `sinkModel`, `summaryModel`, and `neutralModel`
//! extension rows (`["pkg", "type", sub, "method", ..., "kind", "provenance"]`) without needing
//! a `.qll` evaluator.

use serde::{Deserialize, Serialize};

pub const MAX_MAD_ENTRIES: usize = 50_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MadEntryKind {
    Source,
    Sink,
    Summary,
    Neutral,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadEntry {
    pub entry_kind: MadEntryKind,
    pub package_or_type: String,
    pub member_name: String,
    /// e.g. `remote`, `sql-injection`, `command-injection`, `path-injection`, `ssrf`, `xss`, `taint`
    pub security_kind: String,
    pub provenance: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MadCatalog {
    pub entries: Vec<MadEntry>,
}

impl MadCatalog {
    /// Built-in high-precision Models-as-Data catalog covering all 8 supported ecosystems.
    #[must_use]
    pub fn builtin_default() -> Self {
        let mut cat = Self::default();
        let sources: &[(&str, &str, &str)] = &[
            ("flask/fastapi/django", "request.args", "remote"),
            ("flask/fastapi/django", "request.form", "remote"),
            ("flask/fastapi/django", "request.json", "remote"),
            ("flask/fastapi/django", "request.GET", "remote"),
            ("flask/fastapi/django", "request.POST", "remote"),
            ("flask/fastapi/django", "request.query_params", "remote"),
            ("express/http", "req.query", "remote"),
            ("express/http", "req.body", "remote"),
            ("express/http", "req.params", "remote"),
            ("express/http", "req.headers", "remote"),
            ("java.servlet/spring", "getParameter", "remote"),
            ("java.servlet/spring", "getParameterValues", "remote"),
            ("java.servlet/spring", "getParameterMap", "remote"),
            ("java.servlet/spring", "getParameterNames", "remote"),
            ("java.servlet/spring", "getHeader", "remote"),
            ("java.servlet/spring", "getHeaders", "remote"),
            ("java.servlet/spring", "getHeaderNames", "remote"),
            ("java.servlet/spring", "getCookies", "remote"),
            ("java.servlet/spring", "getQueryString", "remote"),
            ("java.servlet/spring", "getInputStream", "remote"),
            ("java.servlet/spring", "getReader", "remote"),
            ("aspnet", "Request.Query", "remote"),
            ("aspnet", "Request.Form", "remote"),
            ("go.net/http", "r.URL.Query", "remote"),
            ("go.net/http", "r.FormValue", "remote"),
            ("rust.axum/actix", "Query(", "remote"),
            ("rust.axum/actix", "Query<", "remote"),
            ("rust.axum/actix", "Path(", "remote"),
            ("rust.axum/actix", "Path<", "remote"),
            ("c.stdlib", "getenv", "remote"),
            ("c.stdlib", "argv", "remote"),
            ("c.net", "recv", "remote"),
            ("github.actions", "github.event.untrusted", "ci-untrusted"),
        ];
        for &(pkg, member, kind) in sources {
            cat.entries.push(MadEntry {
                entry_kind: MadEntryKind::Source,
                package_or_type: pkg.to_owned(),
                member_name: member.to_owned(),
                security_kind: kind.to_owned(),
                provenance: String::from("fdai-builtin-mad"),
            });
        }

        let sinks: &[(&str, &str, &str)] = &[
            // SQL Injection (CWE-89)
            ("db", "execute", "sql-injection"),
            ("db", "executemany", "sql-injection"),
            ("db", "addBatch", "sql-injection"),
            ("db", "executeBatch", "sql-injection"),
            ("db", "raw", "sql-injection"),
            ("db", "query", "sql-injection"),
            ("db", "executeQuery", "sql-injection"),
            ("db", "executeUpdate", "sql-injection"),
            ("db", "prepareStatement", "sql-injection"),
            ("db", "prepareCall", "sql-injection"),
            ("db", "queryForObject", "sql-injection"),
            ("db", "queryForList", "sql-injection"),
            ("db", "queryForRowSet", "sql-injection"),
            ("db", "queryForMap", "sql-injection"),
            ("db", "update", "sql-injection"),
            ("db", "batchUpdate", "sql-injection"),
            ("db", "ExecuteReader", "sql-injection"),
            ("db", "ExecuteNonQuery", "sql-injection"),
            ("db", "QueryContext", "sql-injection"),
            ("db", "ExecContext", "sql-injection"),
            ("db", "sql_query", "sql-injection"),
            // OS Command Injection (CWE-78)
            ("os", "os.system", "command-injection"),
            ("os", "os.popen", "command-injection"),
            ("subprocess", "subprocess.run", "command-injection"),
            ("subprocess", "subprocess.Popen", "command-injection"),
            ("subprocess", "subprocess.call", "command-injection"),
            ("node.child_process", "exec", "command-injection"),
            ("node.child_process", "execSync", "command-injection"),
            ("java.lang", "Runtime.getRuntime().exec", "command-injection"),
            ("java.lang", "r.exec", "command-injection"),
            ("java.lang", "ProcessBuilder", "command-injection"),
            ("java.lang", "pb.command", "command-injection"),
            ("dotnet.diagnostics", "Process.Start", "command-injection"),
            ("go.os/exec", "exec.Command", "command-injection"),
            ("c.stdlib", "system", "command-injection"),
            ("c.stdlib", "popen", "command-injection"),
            ("github.actions", "workflow.run_shell", "command-injection"),
            // Path Traversal (CWE-22)
            ("fs", "open", "path-injection"),
            ("fs", "readFile", "path-injection"),
            ("fs", "readFileSync", "path-injection"),
            ("fs", "fs::read_to_string", "path-injection"),
            ("fs", "fs::read", "path-injection"),
            ("fs", "Files.readString", "path-injection"),
            ("fs", "Files.readAllBytes", "path-injection"),
            ("fs", "Files.newInputStream", "path-injection"),
            ("fs", "Files.newOutputStream", "path-injection"),
            ("fs", "Files.newBufferedReader", "path-injection"),
            ("fs", "Files.newBufferedWriter", "path-injection"),
            ("fs", "Files.createFile", "path-injection"),
            ("fs", "FileInputStream", "path-injection"),
            ("fs", "FileOutputStream", "path-injection"),
            ("fs", "FileWriter", "path-injection"),
            ("fs", "FileReader", "path-injection"),
            ("fs", "java.io.File", "path-injection"),
            ("fs", "File", "path-injection"),
            ("fs", "File.ReadAllText", "path-injection"),
            ("fs", "os.ReadFile", "path-injection"),
            ("fs", "fopen", "path-injection"),
            // SSRF (CWE-918)
            ("http", "requests.get", "ssrf"),
            ("http", "requests.post", "ssrf"),
            ("http", "urllib.request.urlopen", "ssrf"),
            ("http", "fetch", "ssrf"),
            ("http", "axios.get", "ssrf"),
            ("http", "http.Get", "ssrf"),
            ("http", "reqwest::get", "ssrf"),
            ("http", "GetStringAsync", "ssrf"),
            // XSS (CWE-79)
            ("web", "res.send", "xss"),
            ("web", "innerHTML", "xss"),
            ("web", "render_template_string", "xss"),
            ("web", "HtmlResponse", "xss"),
            ("web", "Response.Write", "xss"),
            ("java.servlet", "getWriter().println", "xss"),
            ("java.servlet", "getWriter().print", "xss"),
            ("java.servlet", "getWriter().printf", "xss"),
            ("java.servlet", "getWriter().write", "xss"),
            ("java.servlet", "getWriter().format", "xss"),
            ("java.servlet", "out.println", "xss"),
            ("java.servlet", "out.print", "xss"),
            ("java.servlet", "out.printf", "xss"),
            ("java.servlet", "out.format", "xss"),
            ("java.servlet", "out.write", "xss"),
            // LDAP Injection (CWE-90)
            ("java.jndi", "ctx.search", "ldap-injection"),
            ("java.jndi", "search", "ldap-injection"),
            // XPath Injection (CWE-643)
            ("java.xpath", "xp.compile", "xpath-injection"),
            ("java.xpath", "xp.evaluate", "xpath-injection"),
            ("java.xpath", "xPath.evaluate", "xpath-injection"),
            ("java.xpath", "evaluate", "xpath-injection"),
            // Trust Boundary Violation (CWE-501)
            ("java.servlet", "setAttribute", "trust-boundary"),
            ("java.servlet", "putValue", "trust-boundary"),
            // XXE (CWE-611)
            ("xml", "DocumentBuilder.parse", "xxe"),
            ("xml", "SAXParser.parse", "xxe"),
            ("xml", "etree.fromstring", "xxe"),
            // Open Redirect (CWE-601)
            ("web", "sendRedirect", "open-redirect"),
            ("web", "res.redirect", "open-redirect"),
            // Dynamic Code Execution (CWE-94/95)
            ("eval", "eval", "code-injection"),
            ("eval", "vm.runInNewContext", "code-injection"),
            // Unsafe Deserialization (CWE-502)
            ("serde", "pickle.loads", "unsafe-deserialization"),
            ("serde", "yaml.load", "unsafe-deserialization"),
            ("serde", "ObjectInputStream", "unsafe-deserialization"),
            ("serde", "BinaryFormatter.Deserialize", "unsafe-deserialization"),
            // Buffer Overflow (CWE-120)
            ("c.string", "strcpy", "buffer-overflow"),
            ("c.string", "strcat", "buffer-overflow"),
            ("c.stdio", "sprintf", "buffer-overflow"),
            ("c.stdio", "gets", "buffer-overflow"),
        ];
        for &(pkg, member, kind) in sinks {
            cat.entries.push(MadEntry {
                entry_kind: MadEntryKind::Sink,
                package_or_type: pkg.to_owned(),
                member_name: member.to_owned(),
                security_kind: kind.to_owned(),
                provenance: String::from("fdai-builtin-mad"),
            });
        }

        cat
    }

    /// Parses CodeQL Models-as-Data YAML (`extensions: ... extensible: sourceModel/sinkModel/summaryModel/neutralModel`).
    pub fn load_mad_yaml(&mut self, yaml_text: &str) -> usize {
        let mut active_kind: Option<MadEntryKind> = None;
        let mut added = 0_usize;

        for raw in yaml_text.lines() {
            if self.entries.len() >= MAX_MAD_ENTRIES {
                break;
            }
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("extensible:") {
                let name = rest.trim().trim_matches(['"', '\'']);
                active_kind = match name {
                    "sourceModel" => Some(MadEntryKind::Source),
                    "sinkModel" => Some(MadEntryKind::Sink),
                    "summaryModel" => Some(MadEntryKind::Summary),
                    "neutralModel" => Some(MadEntryKind::Neutral),
                    _ => None,
                };
                continue;
            }
            let Some(kind) = active_kind else {
                continue;
            };
            if let Some(bracketed) = line.strip_prefix("- [").and_then(|s| s.strip_suffix(']')) {
                let cols = split_yaml_tuple(bracketed);
                // CodeQL MaD standard tuple:
                // [0]=package, [1]=type, [2]=subtypes, [3]=name, [4]=signature, [5]=ext, [6]=input/output, [7]=kind, [8]=provenance
                if cols.len() >= 8 {
                    let pkg = if cols[1].is_empty() {
                        cols[0].clone()
                    } else {
                        format!("{}.{}", cols[0], cols[1])
                    };
                    let member = cols[3].clone();
                    let sec_kind = cols[cols.len() - 2].clone();
                    let prov = cols[cols.len() - 1].clone();
                    if !member.is_empty() {
                        self.entries.push(MadEntry {
                            entry_kind: kind,
                            package_or_type: pkg,
                            member_name: member,
                            security_kind: sec_kind,
                            provenance: prov,
                        });
                        added += 1;
                    }
                }
            }
        }
        added
    }

    #[must_use]
    pub fn is_source_match(&self, snippet: &str, name: &str, qual: &str) -> bool {
        self.entries.iter().any(|e| {
            e.entry_kind == MadEntryKind::Source
                && (name == e.member_name
                    || qual.ends_with(&format!("::{}", e.member_name))
                    || qual.ends_with(&format!(".{}", e.member_name))
                    || contains_bounded_pattern(snippet, &e.member_name))
        })
    }

    #[must_use]
    pub fn is_neutral_match(&self, name: &str, qual: &str) -> bool {
        self.entries.iter().any(|e| {
            e.entry_kind == MadEntryKind::Neutral
                && (name == e.member_name
                    || name.ends_with(&format!(".{}", e.member_name))
                    || qual.ends_with(&format!(".{}", e.member_name))
                    || qual.ends_with(&format!("::{}", e.member_name)))
        })
    }

    #[must_use]
    pub fn matches_sink(&self, security_kind: &str, name: &str, qual: &str, snippet: &str) -> bool {
        self.entries.iter().any(|e| {
            e.entry_kind == MadEntryKind::Sink
                && e.security_kind == security_kind
                && (name == e.member_name
                    || name.ends_with(&format!(".{}", e.member_name))
                    || name.ends_with(&format!("::{}", e.member_name))
                    || qual.ends_with(&format!(".{}", e.member_name))
                    || qual.ends_with(&format!("::{}", e.member_name))
                    || (e.member_name.contains('.') && contains_bounded_pattern(snippet, &e.member_name)))
        })
    }
}

fn contains_bounded_pattern(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0;
    while let Some(slice) = haystack.get(start..) {
        let Some(pos) = slice.find(needle) else {
            break;
        };
        let abs = start + pos;
        let left_ok = abs == 0 || !is_id(n[0]) || !is_id(h[abs - 1]);
        let end = abs + n.len();
        let right_ok = end >= h.len() || !is_id(n[n.len() - 1]) || !is_id(h[end]);
        if left_ok && right_ok {
            return true;
        }
        // Advance to the next valid UTF-8 character boundary.
        let step = haystack[abs..]
            .chars()
            .next()
            .map_or(1, char::len_utf8);
        start = abs + step;
    }
    false
}

fn split_yaml_tuple(inner: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut quote_ch = '"';
    for ch in inner.chars() {
        if in_quote {
            if ch == quote_ch {
                in_quote = false;
            } else {
                cur.push(ch);
            }
        } else {
            match ch {
                '"' | '\'' => {
                    in_quote = true;
                    quote_ch = ch;
                }
                ',' => {
                    out.push(cur.trim().to_owned());
                    cur.clear();
                }
                _ => cur.push(ch),
            }
        }
    }
    out.push(cur.trim().to_owned());
    out
}
