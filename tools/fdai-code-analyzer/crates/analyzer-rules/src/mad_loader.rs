// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CodeQL Models-as-Data (MaD) Native YAML/CSV Loader + Built-in 8-Language Security Models.
//!
//! Natively ingests CodeQL-style `sourceModel`, `sinkModel`, `summaryModel`, and `neutralModel`
//! extension rows (`["pkg", "type", sub, "method", ..., "kind", "provenance"]`) without needing
//! a `.qll` evaluator.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::ac_prefilter::MultiPatternAutomaton;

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
    #[serde(skip)]
    source_indices: Vec<usize>,
    #[serde(skip)]
    source_exact: BTreeSet<String>,
    #[serde(skip)]
    source_ac: Option<MultiPatternAutomaton>,
    #[serde(skip)]
    neutral_indices: Vec<usize>,
    #[serde(skip)]
    neutral_tails: BTreeSet<String>,
    #[serde(skip)]
    sink_by_tail: BTreeMap<String, Vec<usize>>,
    #[serde(skip)]
    dotted_sink_indices: Vec<usize>,
    #[serde(skip)]
    dotted_sink_ac: Option<MultiPatternAutomaton>,
}

#[inline]
fn member_tail(s: &str) -> &str {
    s.rsplit(['.', ':']).next().unwrap_or(s)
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
            ("flask/fastapi/django", "request.cookies", "remote"),
            ("flask/fastapi/django", "request.headers", "remote"),
            ("flask/fastapi/django", "request.values", "remote"),
            ("flask/fastapi/django", "request.data", "remote"),
            ("flask/fastapi/django", "request.get_data", "remote"),
            ("flask/fastapi/django", "request.query_string", "remote"),
            ("flask/fastapi/django", "request.full_path", "remote"),
            ("flask/fastapi/django", "get_form_parameter", "remote"),
            ("flask/fastapi/django", "get_header", "remote"),
            ("flask/fastapi/django", "get_cookie", "remote"),
            ("flask/fastapi/django", "get_query_parameter", "remote"),
            ("flask/fastapi/django", "request.GET", "remote"),
            ("flask/fastapi/django", "request.POST", "remote"),
            ("flask/fastapi/django", "request.META", "remote"),
            ("flask/fastapi/django", "request.COOKIES", "remote"),
            ("flask/fastapi/django", "request.query_params", "remote"),
            ("express/http", "req.query", "remote"),
            ("express/http", "req.body", "remote"),
            ("express/http", "req.params", "remote"),
            ("express/http", "req.headers", "remote"),
            ("express/http", "req.cookies", "remote"),
            ("nextjs/web", "searchParams.get", "remote"),
            ("java.servlet/spring", "getParameter", "remote"),
            ("java.servlet/spring", "getParameterValues", "remote"),
            ("java.servlet/spring", "getParameterMap", "remote"),
            ("java.servlet/spring", "getParameterNames", "remote"),
            ("java.servlet/spring", "getHeader", "remote"),
            ("java.servlet/spring", "getHeaders", "remote"),
            ("java.servlet/spring", "getHeaderNames", "remote"),
            ("java.servlet/spring", "getCookies", "remote"),
            ("java.servlet/spring", "getQueryString", "remote"),
            ("aspnet", "QueryString", "remote"),
            ("aspnet", "Request.Query", "remote"),
            ("java.servlet/spring", "getInputStream", "remote"),
            ("java.servlet/spring", "getReader", "remote"),
            ("aspnet", "Request.Query", "remote"),
            ("aspnet", "Request.Form", "remote"),
            ("aspnet", "Request.Headers", "remote"),
            ("aspnet", "Request.Cookies", "remote"),
            ("go.net/http", "r.URL.Query", "remote"),
            ("go.net/http", "r.FormValue", "remote"),
            ("go.net/http", "r.PostFormValue", "remote"),
            ("go.net/http", "r.Header.Get", "remote"),
            ("go.net/http", "r.Cookie", "remote"),
            ("rust.axum/actix", "axum::extract::Query(", "remote"),
            ("rust.axum/actix", "Query<", "remote"),
            ("rust.axum/actix", "axum::extract::Path(", "remote"),
            ("rust.axum/actix", "Path<", "remote"),
            ("rust.axum/actix", "axum::extract::Json(", "remote"),
            ("rust.axum/actix", "Json<", "remote"),
            ("rust.http", "req.param", "remote"),
            ("rust.http", "req.header", "remote"),
            ("rust.http", "req.body_str", "remote"),
            ("rust.http", "req.cookie", "remote"),
            ("rust.http", "req.query", "remote"),
            ("rust.http", "req.form", "remote"),
            ("c.stdlib", "getenv", "remote"),
            ("c.stdlib", "argv", "remote"),
            ("c.stdlib", "fgets", "remote"),
            ("c.stdlib", "scanf", "remote"),
            ("c.stdlib", "fscanf", "remote"),
            ("c.net", "recv", "remote"),
            ("c.net", "recvfrom", "remote"),
            ("github.actions", "github.event.untrusted", "ci-untrusted"),
            // Wave-11 OWASP LLM02: Untrusted LLM Output Sources
            ("openai/llm", "completion.choices", "llm-output"),
            ("openai/llm", "response.output_text", "llm-output"),
            ("openai/llm", "llm_response", "llm-output"),
            ("openai/llm", "llm_output", "llm-output"),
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
            ("db", "ExecuteScalar", "sql-injection"),
            ("db", "SqlCommand", "sql-injection"),
            ("db", "QueryContext", "sql-injection"),
            ("db", "ExecContext", "sql-injection"),
            ("db", "sql_query", "sql-injection"),
            ("db", "sqlx::raw_sql", "sql-injection"),
            ("django.db", "RawSQL", "sql-injection"),
            ("django.db", "objects.raw", "sql-injection"),
            // OS Command Injection (CWE-78)
            ("os", "os.system", "command-injection"),
            ("os", "os.popen", "command-injection"),
            ("subprocess", "subprocess.run", "command-injection"),
            ("subprocess", "subprocess.Popen", "command-injection"),
            ("subprocess", "subprocess.call", "command-injection"),
            ("node.child_process", "exec", "command-injection"),
            ("node.child_process", "execSync", "command-injection"),
            ("node.child_process", "spawnSync", "command-injection"),
            ("rust.process", "Command::new", "command-injection"),
            ("rust.process", "Command::new.arg", "command-injection"),
            ("rust.process", "Command::new.args", "command-injection"),
            ("rust.process", "std::process::Command::new", "command-injection"),
            ("java.lang", "Runtime.getRuntime().exec", "command-injection"),
            ("java.lang", "r.exec", "command-injection"),
            ("java.lang", "ProcessBuilder", "command-injection"),
            ("java.lang", "pb.command", "command-injection"),
            ("dotnet.diagnostics", "Process.Start", "command-injection"),
            ("dotnet.diagnostics", "ProcessStartInfo", "command-injection"),
            ("go.os/exec", "exec.Command", "command-injection"),
            ("c.stdlib", "system", "command-injection"),
            ("c.stdlib", "popen", "command-injection"),
            ("c.posix", "execl", "command-injection"),
            ("c.posix", "execlp", "command-injection"),
            ("c.posix", "execle", "command-injection"),
            ("c.posix", "execv", "command-injection"),
            ("c.posix", "execvp", "command-injection"),
            ("c.posix", "execve", "command-injection"),
            ("c.posix", "EXECL", "command-injection"),
            ("c.posix", "EXECLP", "command-injection"),
            ("c.posix", "SYSTEM", "command-injection"),
            ("c.posix", "POPEN", "command-injection"),
            ("github.actions", "workflow.run_shell", "command-injection"),
            // Path Traversal (CWE-22)
            ("fs", "open", "path-injection"),
            ("fs", "codecs.open", "path-injection"),
            ("fs", "io.open", "path-injection"),
            ("fs", "pathlib.Path", "path-injection"),
            ("fs", "exists", "path-injection"),
            ("fs", "read_text", "path-injection"),
            ("fs", "read_bytes", "path-injection"),
            ("fs", "os.path.exists", "path-injection"),
            ("fs", "readFile", "path-injection"),
            ("fs", "readFileSync", "path-injection"),
            ("fs", "fs::read_to_string", "path-injection"),
            ("fs", "std::fs::read_to_string", "path-injection"),
            ("fs", "tokio::fs::read_to_string", "path-injection"),
            ("fs", "fs::read", "path-injection"),
            ("fs", "std::fs::read", "path-injection"),
            ("fs", "fs::write", "path-injection"),
            ("fs", "std::fs::write", "path-injection"),
            ("fs", "std::fs::remove_file", "path-injection"),
            ("fs", "std::fs::File::open", "path-injection"),
            ("fs", "os.Open", "path-injection"),
            ("fs", "os.OpenFile", "path-injection"),
            ("fs", "File.ReadAllBytes", "path-injection"),
            ("fs", "File.OpenRead", "path-injection"),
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
            // Kotlin / PHP / Ruby / Swift Mega-Leap 12-Language Sinks
            ("php.sql", "mysqli_query", "sql-injection"),
            ("php.sql", "pg_query", "sql-injection"),
            ("php.cmd", "shell_exec", "command-injection"),
            ("php.cmd", "passthru", "command-injection"),
            ("php.xss", "echo", "xss"),
            ("php.deser", "unserialize", "deserialization"),
            ("ruby.sql", "ActiveRecord.where", "sql-injection"),
            ("ruby.sql", "find_by_sql", "sql-injection"),
            ("ruby.cmd", "Kernel.system", "command-injection"),
            ("ruby.deser", "Marshal.load", "deserialization"),
            ("swift.cmd", "Process.launchedProcess", "command-injection"),
            ("swift.sql", "sqlite3_exec", "sql-injection"),
            ("kotlin.sql", "createNativeQuery", "sql-injection"),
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
            ("web", "res.render", "xss"),
            ("web", "innerHTML", "xss"),
            ("web", "dangerouslySetInnerHTML", "xss"),
            ("web", "document.write", "xss"),
            ("web", "render_template_string", "xss"),
            ("web", "http.response.write", "xss"),
            ("django.web", "mark_safe", "xss"),
            ("django.web", "HttpResponse", "xss"),
            ("fastapi.web", "HTMLResponse", "xss"),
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
            ("python.ldap", "search_s", "ldap-injection"),
            ("python.ldap", "search_ext", "ldap-injection"),
            ("python.ldap", "search_ext_s", "ldap-injection"),
            // XPath Injection (CWE-643)
            ("java.xpath", "xp.compile", "xpath-injection"),
            ("java.xpath", "xp.evaluate", "xpath-injection"),
            ("java.xpath", "xPath.evaluate", "xpath-injection"),
            ("java.xpath", "evaluate", "xpath-injection"),
            ("python.lxml", "lxml.etree.XPath", "xpath-injection"),
            ("python.lxml", "etree.XPath", "xpath-injection"),
            ("python.lxml", "xpath", "xpath-injection"),
            ("python.elementpath", "elementpath.select", "xpath-injection"),
            // Trust Boundary Violation (CWE-501)
            ("java.servlet", "setAttribute", "trust-boundary"),
            ("java.servlet", "putValue", "trust-boundary"),
            ("python.flask", "flask.session.__setitem__", "trust-boundary"),
            ("python.flask", "session.__setitem__", "trust-boundary"),
            // XXE (CWE-611)
            ("xml", "DocumentBuilder.parse", "xxe"),
            ("xml", "SAXParser.parse", "xxe"),
            ("xml", "etree.fromstring", "xxe"),
            ("xml", "xml.dom.minidom.parseString", "xxe"),
            ("xml", "minidom.parseString", "xxe"),
            ("xml", "xml.sax.parseString", "xxe"),
            // Open Redirect (CWE-601)
            ("web", "sendRedirect", "open-redirect"),
            ("web", "res.redirect", "open-redirect"),
            ("web", "Response.Redirect", "open-redirect"),
            ("go.net/http", "http.Redirect", "open-redirect"),
            ("fastapi.web", "RedirectResponse", "open-redirect"),
            ("python.flask", "flask.redirect", "open-redirect"),
            ("python.flask", "redirect", "open-redirect"),
            // Prototype Pollution / Mass Assignment (CWE-1321)
            ("js.object", "Object.assign", "prototype-pollution"),
            ("js.lodash", "_.merge", "prototype-pollution"),
            ("js.lodash", "lodash.merge", "prototype-pollution"),
            // NoSQL Injection (CWE-943)
            ("mongodb", "collection.find", "nosql-injection"),
            ("mongodb", "collection.findOne", "nosql-injection"),
            ("mongodb", "findOne", "nosql-injection"),
            // Server-Side Template Injection — SSTI (CWE-1336)
            ("python.jinja2", "jinja2.Template", "ssti"),
            ("python.mako", "mako.template.Template", "ssti"),
            ("node.ejs", "ejs.render", "ssti"),
            ("node.pug", "pug.render", "ssti"),
            // Expression Language / SpEL / OGNL Injection (CWE-917)
            ("java.spring", "parseExpression", "el-injection"),
            ("java.ognl", "Ognl.getValue", "el-injection"),
            ("java.mvel", "MVEL.eval", "el-injection"),
            // Go text/template XSS (CWE-79)
            ("go.text/template", "text/template.Execute", "xss"),
            // Dynamic Code Execution (CWE-94/95)
            ("eval", "eval", "code-injection"),
            ("eval", "exec", "code-injection"),
            ("eval", "compile", "code-injection"),
            ("eval", "vm.runInNewContext", "code-injection"),
            ("eval", "new Function", "code-injection"),
            // Wave-11 OWASP LLM01: Prompt Injection Sinks (CWE-74)
            ("openai/llm", "chat.completions.create", "llm-prompt-injection"),
            ("openai/llm", "completions.create", "llm-prompt-injection"),
            ("openai/llm", "responses.create", "llm-prompt-injection"),
            ("anthropic/llm", "messages.create", "llm-prompt-injection"),
            ("langchain/llm", "PromptTemplate.from_template", "llm-prompt-injection"),
            ("gemini/llm", "generate_content", "llm-prompt-injection"),
            // Wave-11 HTTP Header / CRLF Injection (CWE-113)
            ("http.header", "res.setHeader", "crlf-header-injection"),
            ("http.header", "response.setHeader", "crlf-header-injection"),
            ("http.header", "response.addHeader", "crlf-header-injection"),
            ("http.header", "w.Header().Set", "crlf-header-injection"),
            // Unrestricted File Upload / Unsafe Filename (CWE-434)
            ("web.upload", "file.save", "file-upload"),
            ("web.upload", "transferTo", "file-upload"),
            ("web.upload", "SaveAs", "file-upload"),
            // Mass Assignment / Over-Posting (CWE-915)
            ("orm", "Model.create", "mass-assignment"),
            ("orm", "findByIdAndUpdate", "mass-assignment"),
            ("orm", "updateAttributes", "mass-assignment"),
            // Log Injection (CWE-117)
            ("logging", "logger.info", "log-injection"),
            ("logging", "logger.warning", "log-injection"),
            ("logging", "logger.error", "log-injection"),
            ("logging", "logging.info", "log-injection"),
            // Unsafe Deserialization (CWE-502 — incl. ML model pickle & Java XMLDecoder/XStream)
            ("serde", "pickle.loads", "unsafe-deserialization"),
            ("serde", "pickle.load", "unsafe-deserialization"),
            ("serde", "_pickle.loads", "unsafe-deserialization"),
            ("serde", "yaml.load", "unsafe-deserialization"),
            ("serde", "yaml.unsafe_load", "unsafe-deserialization"),
            ("serde", "marshal.loads", "unsafe-deserialization"),
            ("serde", "joblib.load", "unsafe-deserialization"),
            ("serde", "dill.loads", "unsafe-deserialization"),
            ("serde", "cloudpickle.loads", "unsafe-deserialization"),
            ("serde", "shelve.open", "unsafe-deserialization"),
            ("serde", "ObjectInputStream", "unsafe-deserialization"),
            ("serde", "XMLDecoder", "unsafe-deserialization"),
            ("serde", "xstream.fromXML", "unsafe-deserialization"),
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

        cat.rebuild_index();
        cat
    }

    /// Rebuilds the internal O(log N) tail-indexed lookup tables & compiled single-pass
    /// Aho-Corasick automata for ultra-fast zero-allocation source/neutral/sink matching.
    pub fn rebuild_index(&mut self) {
        self.source_indices.clear();
        self.source_exact.clear();
        self.neutral_indices.clear();
        self.neutral_tails.clear();
        self.sink_by_tail.clear();
        self.dotted_sink_indices.clear();
        let mut src_pats: Vec<(&str, u32)> = Vec::new();
        let mut dot_pats: Vec<(&str, u32)> = Vec::new();
        for (idx, e) in self.entries.iter().enumerate() {
            match e.entry_kind {
                MadEntryKind::Source => {
                    self.source_indices.push(idx);
                    self.source_exact.insert(e.member_name.clone());
                    if let Ok(id) = u32::try_from(idx) {
                        src_pats.push((e.member_name.as_str(), id));
                    }
                }
                MadEntryKind::Neutral => {
                    self.neutral_indices.push(idx);
                    self.neutral_tails.insert(member_tail(&e.member_name).to_owned());
                }
                MadEntryKind::Sink => {
                    self.sink_by_tail
                        .entry(member_tail(&e.member_name).to_owned())
                        .or_default()
                        .push(idx);
                    if e.member_name.contains('.') {
                        self.dotted_sink_indices.push(idx);
                        if let Ok(id) = u32::try_from(idx) {
                            dot_pats.push((e.member_name.as_str(), id));
                        }
                    }
                }
                MadEntryKind::Summary => {}
            }
        }
        self.source_ac = if src_pats.is_empty() {
            None
        } else {
            Some(MultiPatternAutomaton::build(&src_pats, false))
        };
        self.dotted_sink_ac = if dot_pats.is_empty() {
            None
        } else {
            Some(MultiPatternAutomaton::build(&dot_pats, false))
        };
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
        if added > 0 {
            self.rebuild_index();
        }
        added
    }

    #[must_use]
    pub fn is_source_match(&self, snippet: &str, name: &str, qual: &str) -> bool {
        if let Some(ref ac) = self.source_ac {
            if self.source_exact.contains(name) || self.source_exact.contains(qual) {
                return true;
            }
            if !qual.is_empty()
                && ac.any_match(qual, false, |id| {
                    self.entries.get(id as usize).is_some_and(|e| {
                        ends_with_sep(qual, "::", &e.member_name)
                            || ends_with_sep(qual, ".", &e.member_name)
                    })
                })
            {
                return true;
            }
            return ac.any_match(snippet, false, |id| {
                self.entries
                    .get(id as usize)
                    .is_some_and(|e| contains_bounded_pattern(snippet, &e.member_name))
            });
        }
        self.entries.iter().any(|e| {
            e.entry_kind == MadEntryKind::Source
                && (name == e.member_name
                    || qual == e.member_name
                    || ends_with_sep(qual, "::", &e.member_name)
                    || ends_with_sep(qual, ".", &e.member_name)
                    || contains_bounded_pattern(snippet, &e.member_name))
        })
    }

    #[must_use]
    pub fn is_neutral_match(&self, name: &str, qual: &str) -> bool {
        if !self.neutral_indices.is_empty() {
            let n_tail = member_tail(name);
            let q_tail = member_tail(qual);
            if !self.neutral_tails.contains(n_tail) && !self.neutral_tails.contains(q_tail) {
                return false;
            }
            return self.neutral_indices.iter().any(|&idx| {
                let Some(e) = self.entries.get(idx) else {
                    return false;
                };
                name == e.member_name
                    || qual == e.member_name
                    || ends_with_sep(name, ".", &e.member_name)
                    || ends_with_sep(qual, ".", &e.member_name)
                    || ends_with_sep(qual, "::", &e.member_name)
            });
        }
        self.entries.iter().any(|e| {
            e.entry_kind == MadEntryKind::Neutral
                && (name == e.member_name
                    || qual == e.member_name
                    || ends_with_sep(name, ".", &e.member_name)
                    || ends_with_sep(qual, ".", &e.member_name)
                    || ends_with_sep(qual, "::", &e.member_name))
        })
    }

    #[must_use]
    pub fn matches_sink(&self, security_kind: &str, name: &str, qual: &str, snippet: &str) -> bool {
        self.entries.iter().any(|e| {
            e.entry_kind == MadEntryKind::Sink
                && e.security_kind == security_kind
                && (name == e.member_name
                    || qual == e.member_name
                    || ends_with_sep(name, ".", &e.member_name)
                    || ends_with_sep(name, "::", &e.member_name)
                    || ends_with_sep(qual, ".", &e.member_name)
                    || ends_with_sep(qual, "::", &e.member_name)
                    || (e.member_name.contains('.') && contains_bounded_pattern(snippet, &e.member_name)))
        })
    }

    /// Single-pass indexed zero-allocation sink matcher returning all matching `security_kind` slices.
    pub fn for_each_matching_sink_kind<F: FnMut(&str)>(
        &self,
        name: &str,
        qual: &str,
        snippet: &str,
        mut on_match: F,
    ) {
        if !self.sink_by_tail.is_empty() {
            let n_tail = member_tail(name);
            let q_tail = member_tail(qual);
            if let Some(idxs) = self.sink_by_tail.get(n_tail) {
                for &idx in idxs {
                    if let Some(e) = self.entries.get(idx) {
                        if name == e.member_name
                            || qual == e.member_name
                            || ends_with_sep(name, ".", &e.member_name)
                            || ends_with_sep(name, "::", &e.member_name)
                            || ends_with_sep(qual, ".", &e.member_name)
                            || ends_with_sep(qual, "::", &e.member_name)
                        {
                            on_match(e.security_kind.as_str());
                        }
                    }
                }
            }
            if q_tail != n_tail {
                if let Some(idxs) = self.sink_by_tail.get(q_tail) {
                    for &idx in idxs {
                        if let Some(e) = self.entries.get(idx) {
                            if qual == e.member_name
                                || ends_with_sep(qual, ".", &e.member_name)
                                || ends_with_sep(qual, "::", &e.member_name)
                            {
                                on_match(e.security_kind.as_str());
                            }
                        }
                    }
                }
            }
            if snippet.contains('.') {
                if let Some(ref dot_ac) = self.dotted_sink_ac {
                    dot_ac.for_each_match(snippet, false, |id| {
                        if let Some(e) = self.entries.get(id as usize) {
                            if contains_bounded_pattern(snippet, &e.member_name) {
                                on_match(e.security_kind.as_str());
                            }
                        }
                    });
                } else {
                    for &idx in &self.dotted_sink_indices {
                        if let Some(e) = self.entries.get(idx) {
                            if contains_bounded_pattern(snippet, &e.member_name) {
                                on_match(e.security_kind.as_str());
                            }
                        }
                    }
                }
            }
            return;
        }
        for e in &self.entries {
            if e.entry_kind != MadEntryKind::Sink {
                continue;
            }
            if name == e.member_name
                || qual == e.member_name
                || ends_with_sep(name, ".", &e.member_name)
                || ends_with_sep(name, "::", &e.member_name)
                || ends_with_sep(qual, ".", &e.member_name)
                || ends_with_sep(qual, "::", &e.member_name)
                || (e.member_name.contains('.') && contains_bounded_pattern(snippet, &e.member_name))
            {
                on_match(e.security_kind.as_str());
            }
        }
    }
}

#[inline]
fn ends_with_sep(haystack: &str, sep: &str, suffix: &str) -> bool {
    if let Some(prefix) = haystack.strip_suffix(suffix) {
        prefix.ends_with(sep)
    } else {
        false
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
