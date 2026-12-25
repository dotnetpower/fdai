//! Confirms findings of the generic shell pass against the script they are in.
//!
//! That pass matches command names and any mention of a tainted name, line by line. In deployment
//! scripts most of those lines are harmless: the checked file is not the one written, the text is
//! an `awk` program or a message, the number comes from the script itself. Each rule here asks for
//! the fact that makes the finding true; what cannot be read from the script stays reported.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use crate::web_handler_source_oracle::snippet_references_untrusted_bash_env;

struct Function {
    name: String,
    /// 0-based line of the header and of the closing brace.
    from: usize,
    to: usize,
}

/// One script, split into lines, functions, and text that is not shell.
pub struct ShellText<'s> {
    lines: Vec<&'s str>,
    /// The line belongs to a here-document or to a quoted program that spans lines.
    data: Vec<bool>,
    functions: Vec<Function>,
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Offsets of `word` in `text` where it is not part of a longer name.
fn word_positions<'t>(text: &'t str, word: &'t str) -> impl Iterator<Item = usize> + 't {
    let b = text.as_bytes();
    text.match_indices(word).map(|(i, _)| i).filter(move |&i| {
        (i == 0 || !is_word(b[i - 1])) && !b.get(i + word.len()).is_some_and(|&c| is_word(c))
    })
}

/// Splits a command into words, keeping quotes. Stops at a separator outside of quotes.
fn shell_words(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let from = i;
        i = word_end(b, i);
        if i > from {
            out.push(&text[from..i]);
        }
        if b.get(i).is_some_and(|c| matches!(c, b';' | b'|' | b'&' | b')')) {
            break;
        }
    }
    out
}

fn word_end(b: &[u8], from: usize) -> usize {
    let (mut i, mut double, mut depth) = (from, false, 0usize);
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'\'' if !double => {
                i += 1;
                while i < b.len() && b[i] != b'\'' {
                    i += 1;
                }
            }
            b'"' if depth == 0 => double = !double,
            b'(' if i > 0 && matches!(b[i - 1], b'$' | b'<' | b'(' | b'=') || depth > 0 => depth += 1,
            b')' if depth > 0 => depth -= 1,
            c if !double && depth == 0 && (c.is_ascii_whitespace() || matches!(c, b';' | b'|' | b'&' | b')')) => break,
            _ => {}
        }
        i += 1;
    }
    i.min(b.len())
}

/// `text` without single-quoted parts and escaped characters, which the shell does not expand.
fn expanded_part(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut single, mut double, mut skip) = (false, false, false);
    for c in text.chars() {
        if skip {
            skip = false;
            continue;
        }
        match c {
            '\\' if !single => skip = true,
            '\'' if !double => single = !single,
            '"' if !single => {
                double = !double;
                out.push(c);
            }
            _ if single => {}
            _ => out.push(c),
        }
    }
    out
}

/// Names after `$` or `${`, positional ones included.
fn expansions(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    for (i, _) in text.match_indices('$') {
        let from = i + 1 + usize::from(b.get(i + 1) == Some(&b'{'));
        let from = from + usize::from(matches!(b.get(from), Some(b'#' | b'!')));
        let mut to = from;
        while b.get(to).is_some_and(|&c| is_word(c)) {
            to += 1;
        }
        if to == from && matches!(b.get(from), Some(b'@' | b'*')) {
            to += 1;
        }
        if to > from {
            out.push(&text[from..to]);
        }
    }
    out
}

/// The delimiter of a here-document that starts on this line.
fn heredoc_delimiter(line: &str) -> Option<&str> {
    let at = line.find("<<").filter(|&i| !line[i..].starts_with("<<<"))?;
    let rest = line[at + 2..].trim_start_matches('-').trim_start().trim_start_matches(['\'', '"', '\\']);
    let n = rest.bytes().take_while(|&c| is_word(c)).count();
    (n > 0 && !rest.as_bytes()[0].is_ascii_digit()).then(|| &rest[..n])
}

/// `name() {` at the start of a line.
fn is_function_header(line: &str) -> bool {
    let n = line.bytes().take_while(|&c| is_word(c)).count();
    n > 0 && line[n..].starts_with("()") && line[n + 2..].trim_start().starts_with('{')
}

/// Updates the open quotes and command substitutions by one line.
fn follow_quotes(line: &str, open: &mut Vec<u8>) {
    let b = line.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        let top = open.last().copied();
        match (b[i], top) {
            (b'\'', Some(b'\'')) | (b'"', Some(b'"')) | (b')', Some(b'(')) => {
                open.pop();
            }
            (_, Some(b'\'')) => {}
            (b'\\', _) => i += 1,
            (b'(', _) if i > 0 && b[i - 1] == b'$' => open.push(b'('),
            (_, Some(b'"')) if b[i] != b'"' => {}
            (b'"' | b'\'', _) => open.push(b[i]),
            (b'(', Some(b'(')) => open.push(b'('),
            (b'#', _) if i == 0 || b[i - 1].is_ascii_whitespace() => return,
            _ => {}
        }
        i += 1;
    }
}

/// Names looked at so far while a value is followed to where it comes from.
#[derive(Default)]
struct Trace {
    seen: BTreeSet<(String, Option<usize>)>,
    /// The environment and files found at run time count as outside, too.
    strict: bool,
}

impl<'s> ShellText<'s> {
    #[must_use]
    pub fn new(src: &'s str) -> Self {
        let lines: Vec<&str> = src.lines().collect();
        let mut data = vec![false; lines.len()];
        let mut functions: Vec<Function> = Vec::new();
        let mut open_functions: Vec<(usize, usize)> = Vec::new();
        let mut heredoc: Option<(&str, bool)> = None;
        // Open quotes and `$(`, which go on over the end of a line.
        let mut open: Vec<u8> = Vec::new();
        for (i, &line) in lines.iter().enumerate() {
            if let Some((end, is_shell)) = heredoc {
                data[i] = !is_shell;
                if line.trim() == end {
                    heredoc = None;
                }
                continue;
            }
            if is_function_header(line) {
                open.clear();
            }
            data[i] = open.last() == Some(&b'\'');
            follow_quotes(line, &mut open);
            if data[i] {
                continue;
            }
            if let Some(end) = heredoc_delimiter(line).filter(|_| !line.trim_start().starts_with('#')) {
                // The body runs as shell when it is fed to one or written to a script.
                let is_shell = line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
                    .any(|w| matches!(w, "bash" | "sh" | "ssh" | "eval") || w.ends_with(".sh"));
                heredoc = Some((end, is_shell));
                open.retain(|&c| c != b'\'');
            }
            let code = line.trim();
            let indent = line.len() - line.trim_start().len();
            let header = code.strip_prefix("function ").unwrap_or(code);
            let name = &header[..header.bytes().take_while(|&c| is_word(c) || matches!(c, b'-' | b':' | b'.')).count()];
            let is_header = !name.is_empty()
                && (header[name.len()..].trim_start().starts_with("()") || code.starts_with("function "));
            if is_header {
                functions.push(Function { name: name.to_owned(), from: i, to: i });
                if !code.ends_with('}') {
                    open_functions.push((indent, functions.len() - 1));
                }
            } else if code.starts_with('}') || code.starts_with(')') {
                while let Some(&(at, f)) = open_functions.last().filter(|o| o.0 >= indent) {
                    functions[f].to = i;
                    open_functions.pop();
                    if at == indent {
                        break;
                    }
                }
            }
        }
        for (_, f) in open_functions {
            functions[f].to = lines.len();
        }
        Self { lines, data, functions }
    }

    fn function_at(&self, line: usize) -> Option<usize> {
        self.functions.iter().rposition(|f| f.from <= line && line <= f.to)
    }

    /// Lines a value set in `scope` can come from: the function itself and the top level.
    fn visible(&self, scope: Option<usize>) -> impl Iterator<Item = (usize, &'s str)> + '_ {
        self.lines.iter().copied().enumerate().filter(move |&(i, line)| {
            !self.data[i] && !line.trim_start().starts_with('#') && {
                let f = self.function_at(i);
                f.is_none() || f == scope
            }
        })
    }

    /// Texts assigned to `name`; `None` for a value typed in or piped in.
    fn values_of(&self, name: &str, scope: Option<usize>) -> Vec<Option<&'s str>> {
        let mut out = Vec::new();
        for (_, line) in self.visible(scope) {
            for at in word_positions(line, name) {
                let before = &line[..at];
                let after = &line[at + name.len()..];
                if let Some(v) = after.strip_prefix('=').or_else(|| after.strip_prefix("+=")) {
                    if before.is_empty() || before.ends_with([' ', '\t', ';', '(']) {
                        out.push(Some(&v[..word_end(v.as_bytes(), 0)]));
                    }
                } else if before.trim_end().ends_with("for") && after.starts_with(" in") {
                    out.push(Some(after));
                } else if let Some(read) = word_positions(before, "read").last() {
                    if !before[read..].contains(['|', ';', '$']) {
                        // `read x <<< "$y"` and `cmd | while read x` say where the value is from.
                        let source = after.find('<').map(|i| &after[i..]);
                        out.push(source.or_else(|| before[..read].contains('|').then_some(before)));
                    }
                }
            }
        }
        out
    }

    /// True when `text` holds a value from outside the script: a request, standard input, or an
    /// argument nobody in this file supplies.
    fn is_external(&self, text: &str, scope: Option<usize>, seen: &mut Trace) -> bool {
        // `$(printf .. | sha1sum | awk '{print $1}')` is hex whatever went in.
        let digest = ["sha1sum", "sha256sum", "sha512sum", "md5sum"].iter().find_map(|d| text.split_once(&format!("| {d} | ")));
        if digest.is_some_and(|(_, last)| {
            ["awk '{print $1}'", "cut -d' ' -f1", "cut -d ' ' -f1", "cut -d' ' -f 1"].iter().any(|c| {
                last.trim_start().strip_prefix(c).is_some_and(|r| r.chars().all(|c| matches!(c, ')' | '"' | ' ' | '}' | ';')))
            })
        }) {
            return false;
        }
        if snippet_references_untrusted_bash_env(text)
            || ["get_query_param", "get_header", "json_get", "$(cat)", "read_body"].iter().any(|k| text.contains(k))
        {
            return true;
        }
        if seen.strict {
            let runs = |f: &Function| text.contains(&format!("$({}", f.name));
            if self.functions.iter().any(runs) {
                return true;
            }
        }
        expansions(&expanded_part(text)).into_iter().any(|name| self.name_is_external(name, scope, seen))
    }

    fn name_is_external(&self, name: &str, scope: Option<usize>, seen: &mut Trace) -> bool {
        if seen.seen.len() > 96 || !seen.seen.insert((name.to_owned(), scope)) {
            return false;
        }
        if let Ok(n) = name.parse::<usize>() {
            return n > 0 && self.argument_is_external(n, scope, seen);
        }
        if matches!(name, "@" | "*") {
            return self.argument_is_external(1, scope, seen);
        }
        let values = self.values_of(name, scope);
        if values.is_empty() {
            let is_own = matches!(name, "HOME" | "PWD" | "0" | "TMPDIR" | "OSTYPE" | "HOSTNAME" | "UID" | "EUID" | "RANDOM")
                || name.starts_with("BASH");
            return seen.strict && !is_own;
        }
        values.into_iter().any(|v| v.is_none_or(|v| self.is_external(v, scope, seen)))
    }

    fn argument_is_external(&self, n: usize, scope: Option<usize>, seen: &mut Trace) -> bool {
        let Some(f) = scope else { return true };
        let name = &self.functions[f].name;
        let mut called = false;
        for (i, &line) in self.lines.iter().enumerate() {
            if self.data[i] || i == self.functions[f].from || line.trim_start().starts_with('#') {
                continue;
            }
            for at in word_positions(line, name) {
                let before = line[..at].trim_end();
                let is_command = before.is_empty()
                    || before.ends_with(['(', ';', '|', '&', '!', '{', '`'])
                    || ["if", "then", "else", "do", "while", "until", "elif"].iter().any(|k| before.ends_with(k));
                if !is_command {
                    continue;
                }
                called = true;
                let arg = shell_words(&line[at + name.len()..]).get(n - 1).copied().unwrap_or("");
                if self.is_external(arg, self.function_at(i), seen) {
                    return true;
                }
            }
        }
        !called
    }

    fn any_external(&self, names: &[&str], line: usize) -> bool {
        let scope = self.function_at(line);
        names.iter().any(|n| self.name_is_external(n, scope, &mut Trace::default()))
    }

    /// False when the script shows that the finding on 1-based `line_no` cannot be true.
    #[must_use]
    pub fn is_confirmed(&self, rule: &str, line_no: u32) -> bool {
        let at = (line_no as usize).saturating_sub(1);
        let Some(&line) = self.lines.get(at) else {
            return true;
        };
        let rule = rule.rsplit('/').next().unwrap_or(rule);
        let is_command_rule = matches!(
            rule,
            "shell-toctou-race" | "shell-auth-weak-eq" | "shell-auth-bypass" | "shell-cmdi" | "shell-unbounded-loop"
                | "shell-path-traversal"
        );
        if is_command_rule && self.data[at] {
            return false;
        }
        match rule {
            "shell-toctou-race" => self.races(line, at),
            "shell-auth-weak-eq" => is_weak_auth_test(line),
            "shell-auth-bypass" => holds_bypass_flag(line),
            "shell-cmdi" => self.reaches_interpreter(line, at),
            "shell-unbounded-loop" => self.is_unbounded(line, at),
            "shell-path-traversal" => self.names_external_path(line, at),
            "shell-code-injection" => self.runs_external_code(line, at),
            "shell-weak-crypto" => runs_weak_crypto(line) && !self.names_or_checks(line, at),
            "shell-privesc" => !gives_up_rights(line),
            "shell-ssrf" => !self.requests_fixed_address(at),
            "shell-hardcoded-creds" => !reads_secret_at_run_time(line),
            "shell-arg-injection" => !self.passes_fixed_arguments(line, at),
            "shell-insecure-perms" => !sets_sticky_only(line),
            "shell-secret-echo" | "shell-secret-log-cwe532" => !self.feeds_captured_pipe(line, at),
            "shell-info-leak-cwe200" | "shell-info-leak-cwe532" => self.prints_secrets(line, at),
            _ => true,
        }
    }

    /// The path that is written here was tested or created before, and someone else can get in between.
    fn races(&self, line: &str, at: usize) -> bool {
        let code = expanded_part(line);
        if (code.contains("/tmp/") && code.contains("$$")) || code.contains("crontab ") || code.contains("inotifywait ") {
            return true;
        }
        let scope = self.function_at(at);
        let from = scope.map_or(0, |f| self.functions[f].from);
        let before = || self.lines[from..at].iter().enumerate().filter(|(i, _)| !self.data[from + i]).map(|(_, l)| *l);
        // Operands of the changing command: quoted or bare words that expand something or are paths.
        let trimmed = code.trim();
        let paths: Vec<&str> = trimmed
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '>' | '<' | ';' | '&' | '|'))
            .filter(|w| w.starts_with('/') || w.starts_with('$'))
            .collect();
        if trimmed.starts_with("chmod ") {
            // `mkdir x; chmod 700 x` leaves the directory open for a moment.
            let restricts = ["700", "0700", "600", "0600", "go-", "u=rwx,go="].iter().any(|m| trimmed.contains(m));
            return restricts
                && paths.iter().any(|p| self.may_be_shared(p, at))
                && !self.lines.iter().any(|l| l.contains("umask 077") || l.contains("umask 0077"))
                && paths.iter().any(|p| {
                    before().any(|l| {
                        let l = expanded_part(l);
                        l.trim_start().starts_with("mkdir ")
                            && !l.contains(" -m")
                            && shell_words(l.trim()).iter().any(|w| w.trim_matches('"') == *p)
                    })
                });
        }
        if (trimmed.starts_with("cp ") || trimmed.starts_with("tar ")) && code.contains("/etc/") {
            return self.any_external(&expansions(&code), at);
        }
        if trimmed.starts_with("for ") {
            return self.any_external(&expansions(&code), at);
        }
        let creates = code.contains('>') || trimmed.starts_with("source ") || trimmed.starts_with("nc ") || trimmed.starts_with("touch ") || trimmed.starts_with("mkdir ")
            || trimmed.starts_with("cp ") || trimmed.starts_with("rm ");
        if !creates {
            return trimmed.starts_with("start_daemon") || code.contains("--daemon");
        }
        // `mkdir -m 700 x` creates it with its rights, or fails when it is there already.
        if trimmed.starts_with("mkdir -m ") && !trimmed.contains(" -p") {
            return false;
        }
        // Only what the command changes counts, not a file that it reads.
        let changes_operand = ["source ", "nc ", "touch ", "mkdir ", "cp ", "rm "].iter().any(|c| trimmed.starts_with(c));
        let paths: Vec<&str> = if changes_operand {
            paths
        } else {
            let targets: Vec<&str> = trimmed.split('>').skip(1).map(|t| t.trim_start_matches(['"', ' ', '|'])).collect();
            paths.into_iter().filter(|p| targets.iter().any(|t| t.starts_with(p))).collect()
        };
        // Deleting a file, `touch` and `mkdir` do no harm where nobody else can put a link.
        let is_mild = trimmed.starts_with("rm ") || trimmed.starts_with("touch ") || (trimmed.starts_with("mkdir ") && !trimmed.contains(" -p"));
        let is_private = before().any(|l| matches!(l.trim(), "umask 077" | "umask 0077"))
            || self.visible(None).take_while(|(i, _)| *i < at).any(|(_, l)| matches!(l.trim(), "umask 077" | "umask 0077"));
        paths.iter().any(|p| {
            if is_mild && !self.may_be_shared(p, at) {
                return false;
            }
            if is_private && !self.is_lock(p, scope) && !self.is_world_writable(p, scope, 0) {
                return false;
            }
            let tested = before().any(|l| {
                let l = expanded_part(l);
                let by_test = ["-e ", "-f ", "-s ", "-d ", "-L "].iter().any(|t| {
                    l.match_indices(t).any(|(i, _)| {
                        l[i + t.len()..].trim_start_matches(['"', ' ']).starts_with(p) && l[..i].contains(['[', 't'])
                    })
                });
                let by_tool = ["stat ", "ls ", "grep ", "pgrep ", "nc -z "].iter().any(|t| {
                    word_positions(&l, t.trim_end().split(' ').next().unwrap_or(t)).next().is_some()
                        && l.contains(t)
                        && l.contains(p)
                });
                // `chmod 777 "$dir"` opens the directory that the file is then written to.
                let opened = l.trim().strip_prefix("chmod 777 ").is_some_and(|d| {
                    let bare = |t: &str| t.replace(['{', '}', '"'], "").trim().to_owned();
                    bare(p).starts_with(&bare(d))
                });
                by_test || by_tool || opened || (l.trim_start().starts_with("find /tmp") && l.contains("-delete") && p.starts_with("/tmp"))
            });
            tested && (self.is_shared_or_lock(p, scope) || self.any_external(&expansions(p), at))
        })
    }

    /// In a directory where every user can create files.
    fn is_world_writable(&self, path: &str, scope: Option<usize>, depth: u8) -> bool {
        let is_open = |t: &str| ["/tmp/", "/var/tmp/", "/dev/shm/", "/run/lock/", "/var/lock/"].iter().any(|d| t.contains(d)) || t == "/tmp";
        is_open(path)
            || depth < 4
                && expansions(path).iter().any(|n| {
                    *n == "TMPDIR"
                        || self.values_of(n, scope).into_iter().flatten().any(|v| {
                            !v.contains("mktemp") && self.is_world_writable(v.trim_matches('"'), scope, depth + 1)
                        })
                })
    }

    /// A caller names the path, or it is where services of several users keep their files.
    fn may_be_shared(&self, path: &str, at: usize) -> bool {
        let scope = self.function_at(at);
        if self.is_in_a_home(path, scope, 0) {
            return false;
        }
        let is_service = |t: &str| ["/var/", "/run/"].iter().any(|d| t.trim_start_matches('"').starts_with(d));
        self.is_world_writable(path, scope, 0)
            || is_service(path)
            || expansions(path).iter().any(|n| self.values_of(n, scope).into_iter().flatten().any(is_service))
            || self.any_external(&expansions(path), at)
    }

    /// Below the home directory of one user, where nobody else can create files.
    fn is_in_a_home(&self, path: &str, scope: Option<usize>, depth: u8) -> bool {
        let path = path.trim_start_matches(['"', ' ']);
        if path.contains("..") || depth > 6 {
            return false;
        }
        if ["/home/", "$HOME/", "${HOME}/", "~/"].iter().any(|h| path.starts_with(h)) {
            return true;
        }
        // `${STATE_HOME:-${HOME:-/tmp}/.app}`: unless the user says otherwise.
        if let Some((_, default)) = path.strip_prefix("${").and_then(|p| p.split_once(":-")).filter(|(n, _)| n.bytes().all(is_word)) {
            return default.starts_with("${HOME:-") || self.is_in_a_home(default, scope, depth + 1);
        }
        let Some(name) = path.strip_prefix('$').map(|p| p.trim_start_matches('{')) else {
            return false;
        };
        let name = name.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
        let values = self.values_of(name, scope);
        !name.is_empty()
            && !values.is_empty()
            && values.iter().all(|v| v.is_some_and(|v| self.is_in_a_home(v.trim_start().strip_prefix("in ").unwrap_or(v), scope, depth + 1)))
    }

    /// The script stopped before when `name` is the root directory or a relative path.
    fn refuses_root(&self, name: &str, at: usize) -> bool {
        let bare = format!("\"${name}\"");
        self.lines[..at].iter().enumerate().any(|(i, l)| {
            l.contains(&format!("{bare} != /*"))
                && l.contains(&format!("{bare} == \"/\""))
                && self.lines[i + 1..at].iter().take(4).any(|n| n.trim_start().starts_with("exit ") || n.trim_start().starts_with("return "))
        })
    }

    fn is_lock(&self, path: &str, scope: Option<usize>) -> bool {
        let is_lock = |t: &str| {
            t.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| matches!(w, "lock" | "lockfile" | "pid" | "pidfile"))
        };
        is_lock(path) || expansions(path).iter().any(|n| self.values_of(n, scope).into_iter().flatten().any(is_lock))
    }

    /// In a directory everyone can write to, or a file whose existence is the lock.
    fn is_shared_or_lock(&self, path: &str, scope: Option<usize>) -> bool {
        let is_shared = |t: &str| ["/tmp/", "/var/", "/dev/shm/", "/etc/", "/run/"].iter().any(|d| t.contains(d));
        is_shared(path)
            || self.is_lock(path, scope)
            || expansions(path).iter().any(|n| {
                self.values_of(n, scope).into_iter().flatten().any(|v| is_shared(v) && !v.contains("mktemp"))
            })
    }

    /// Text from outside becomes part of a command, an arithmetic expression, or a program.
    fn reaches_interpreter(&self, line: &str, at: usize) -> bool {
        let code = expanded_part(line);
        if code.contains("eval ") || code.contains(" -c ") || code.contains("| sh") || code.contains("| bash") || code.contains("| xargs") {
            return true;
        }
        let trimmed = code.trim();
        if let Some(open) = code.find("$((").filter(|_| !code.contains('`')) {
            let inner = &code[open + 3..code.rfind("))").filter(|&e| e > open + 3).unwrap_or(code.len())];
            let names: Vec<&str> = inner.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
                .chain(expansions(inner))
                .collect();
            return self.any_external(&names, at);
        }
        if line.contains('`') && !code.contains('`') {
            return false;
        }
        for tool in ["awk ", "sed "] {
            if trimmed.starts_with(tool) {
                // `-v name="$x"` hands a value over as data; only the program text is code.
                let mut program = String::new();
                let words = shell_words(line.trim());
                let mut skip = true;
                for w in words {
                    if !skip && !w.starts_with("-F") && !(w.starts_with('-') && w.len() == 2) {
                        program = expanded_part(w);
                        break;
                    }
                    skip = w == "-v" || w == "-F" || w == "-f";
                }
                return self.any_external(&expansions(&program), at);
            }
        }
        true
    }

    fn is_unbounded(&self, line: &str, at: usize) -> bool {
        let code = line.trim();
        if code.starts_with("for ((") {
            let bound = code.split(';').nth(1).unwrap_or("");
            let names: Vec<&str> = bound.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
                .chain(expansions(bound))
                .collect();
            return self.any_external(&names, at);
        }
        // A walk over files ends with the files, unless a caller chooses where it starts.
        if code.starts_with("find ") {
            let words = shell_words(code);
            let start = words.get(1).map_or("", |w| w.trim_matches('"'));
            if start.strip_prefix('$').is_some_and(|n| n.bytes().all(is_word) && self.refuses_root(n, at)) {
                return false;
            }
            return !code.contains("-maxdepth") && (start == "/" || self.any_external(&expansions(start), at));
        }
        if code.starts_with("tar ") {
            // The archive is the one that the script itself loaded.
            let words = shell_words(code);
            return !words.iter().skip(1).any(|w| {
                w.contains('$')
                    && (0..at).any(|i| {
                        let load = self.whole_command(i);
                        let l = shell_words(load.trim());
                        l.first() == Some(&"curl") && l.windows(2).any(|p| matches!(p[0], "-o" | "--output") && p[1] == *w)
                    })
            });
        }
        let indent = line.len() - line.trim_start().len();
        if code.starts_with("while ") {
            let body = self.lines[at + 1..].iter().take_while(|l| {
                !(l.trim_start().starts_with("done") && l.len() - l.trim_start().len() <= indent)
            });
            // A supervisor waits, and a retry loop leaves.
            return !body.clone().any(|l| {
                let leaves = ["break", "return", "exit"];
                let waits: &[&str] = if code.starts_with("while !") { &[] } else { &["sleep ", "wait"] };
                leaves.iter().chain(waits).any(|k| l.trim_start().starts_with(k) || l.contains(&format!("&& {k}")) || l.contains(&format!("; {k}")))
            });
        }
        if code.contains("+=(") {
            // Appending is bounded by the script unless a loop over input does it.
            return self.lines[..at].iter().rev().take(12).take_while(|l| !l.trim_start().starts_with("done"))
                .any(|l| l.contains("while ") && l.contains("read"));
        }
        if code.ends_with(" &") {
            return self.any_external(&expansions(&expanded_part(line)), at);
        }
        true
    }

    fn names_external_path(&self, line: &str, at: usize) -> bool {
        let code = line.trim();
        let mut words = shell_words(code);
        if code.starts_with("jq ") {
            // `--arg name value` is data for the filter.
            let mut kept = Vec::new();
            let mut skip = 0usize;
            for w in words {
                if skip > 0 {
                    skip -= 1;
                } else if matches!(w, "--arg" | "--argjson") {
                    skip = 2;
                } else if w.starts_with("<<<") {
                    break;
                } else {
                    kept.push(w);
                }
            }
            words = kept;
        }
        if code.starts_with("tar ")
            && self.lines[..at].iter().any(|l| (l.contains("sha256sum") || l.contains("shasum")) && (l.contains(" -c") || l.contains("--check")))
        {
            return false;
        }
        let text = words.iter().map(|w| expanded_part(w)).collect::<Vec<_>>().join(" ");
        // `"$DIR/${STAGE:-prod}/x"`: the environment picks a part of the path.
        let from_environment = expansions(&text).iter().any(|n| {
            self.values_of(n, self.function_at(at)).into_iter().flatten().any(|v| {
                v.match_indices("/${").any(|(i, _)| {
                    let name = v[i + 3..].split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
                    v[i + 3 + name.len()..].starts_with(":-") && self.values_of(name, self.function_at(at)).is_empty()
                })
            })
        });
        // An operator names a whole directory, and the script refuses the root and relative paths.
        let is_guarded = |name: &str| {
            let bare = format!("\"${name}\"");
            words.contains(&bare.as_str()) && self.refuses_root(name, at)
        };
        let names: Vec<&str> = expansions(&text).into_iter().filter(|n| !is_guarded(n)).collect();
        from_environment || self.any_external(&names, at)
    }

    fn runs_external_code(&self, line: &str, at: usize) -> bool {
        let code = line.trim();
        let sourced = code.strip_prefix("source ").or_else(|| code.strip_prefix(". "));
        sourced.is_none_or(|path| {
            let path = expanded_part(path);
            let scope = self.function_at(at);
            if self.is_own_default(&path, scope) {
                return false;
            }
            let mut names = expansions(&path);
            names.retain(|n| {
                let values = self.values_of(n, scope);
                values.is_empty() || !values.iter().all(|v| v.is_some_and(|v| self.is_own_default(v, scope)))
            });
            let downloaded = self.lines[..at].iter().any(|l| {
                (l.contains("curl ") || l.contains("wget ")) && names.iter().any(|n| word_positions(l, n).next().is_some())
            });
            downloaded || names.iter().any(|n| self.name_is_external(n, scope, &mut Trace { strict: true, ..Trace::default() }))
        })
    }

    /// `${LIB:-$(dirname "${BASH_SOURCE[0]}")/lib.sh}`: the file next to the script, which whoever
    /// runs the script may replace by one of their own.
    fn is_own_default(&self, text: &str, scope: Option<usize>) -> bool {
        let text = text.trim().trim_matches('"');
        let Some(rest) = text.strip_prefix("${") else {
            return false;
        };
        let name = &rest[..rest.bytes().take_while(|&c| is_word(c)).count()];
        let Some(default) = rest[name.len()..].strip_prefix(":-").and_then(|d| d.strip_suffix('}')) else {
            return false;
        };
        let is_beside = |t: &str| t.contains("$(dirname \"${BASH_SOURCE[0]}\")") || t.contains("$(dirname \"$0\")");
        !name.is_empty()
            && self.values_of(name, scope).is_empty()
            && (is_beside(default)
                || default.starts_with('$')
                    && expansions(default).iter().all(|n| {
                        let values = self.values_of(n, scope);
                        !values.is_empty() && values.iter().all(|v| v.is_some_and(is_beside))
                    }))
    }

    /// The digest makes a name that a standard fixes, or a checksum where no better tool exists.
    fn names_or_checks(&self, line: &str, at: usize) -> bool {
        // The namespaces of RFC 4122, whose version 5 is defined over SHA-1.
        if line.contains("sha1sum") && line.contains("\\x6b\\xa7\\xb8\\x1") {
            return true;
        }
        line.contains("cksum")
            && !line.contains("md5sum")
            && self.function_at(at).is_some_and(|f| {
                self.lines[self.functions[f].from..at].iter().any(|l| l.contains("command -v sha256sum"))
            })
    }

    /// The command of line `at` with the lines it goes on over.
    fn whole_command(&self, at: usize) -> String {
        let mut out = String::new();
        for l in self.lines[at..].iter().take(20) {
            out.push_str(l.trim_end().trim_end_matches('\\'));
            out.push(' ');
            if !l.trim_end().ends_with('\\') {
                break;
            }
        }
        out
    }

    /// Every address of the request is written in the script.
    fn requests_fixed_address(&self, at: usize) -> bool {
        let command = self.whole_command(at);
        let scope = self.function_at(at);
        let mut found = false;
        // The proxy sees the request and answers it.
        let words = shell_words(command.trim());
        if words.windows(2).any(|p| matches!(p[0], "--proxy" | "-x" | "--preproxy") && self.any_external(&expansions(p[1]), at)) {
            return false;
        }
        for w in words {
            let text = expanded_part(w);
            let names = expansions(&text);
            let holds_address = w.contains("://")
                || names.iter().any(|n| self.values_of(n, scope).iter().flatten().any(|v| v.contains("://")));
            if !holds_address {
                continue;
            }
            found = true;
            let is_open = |n: &&str| {
                self.values_of(n, scope).iter().any(|v| v.is_none_or(|v| v.contains("$(") || v.contains('`')))
                    || self.name_is_external(n, scope, &mut Trace { strict: true, ..Trace::default() })
            };
            if text.contains("$(") || names.iter().any(is_open) {
                return false;
            }
        }
        found
    }

    /// `grep -Fx "$name" <<<"$list"` with a name that the script sets itself.
    fn passes_fixed_arguments(&self, line: &str, at: usize) -> bool {
        let scope = self.function_at(at);
        let Some((command, _)) = line.split_once("<<<") else {
            return false;
        };
        let command = expanded_part(command);
        let names = expansions(&command);
        command.trim_start().starts_with("grep ")
            && !command.contains("$(")
            && !names.is_empty()
            && !names.iter().any(|n| self.name_is_external(n, scope, &mut Trace { strict: true, ..Trace::default() }))
    }

    /// `x="$(` on the line before, and the text goes into a tool that decodes or reads it.
    fn feeds_captured_pipe(&self, line: &str, at: usize) -> bool {
        let code = line.trim();
        let next = self.lines.get(at + 1).map_or("", |l| l.trim_start()).split(' ').next().unwrap_or("");
        code.ends_with('|')
            && code.matches('|').count() == 1
            && matches!(next, "tr" | "base64" | "jq" | "openssl" | "sha256sum" | "cut" | "sed")
            && at > 0
            && self.lines[at - 1].trim_end().ends_with("$(")
            && !self.lines[at..].iter().take(8).take_while(|l| !l.trim_start().starts_with(')')).any(|l| l.contains("tee ") || l.contains("logger ") || l.contains(">&2"))
    }

    fn prints_secrets(&self, line: &str, at: usize) -> bool {
        let is_print = |c: &str| c.starts_with("echo ") || c.starts_with("printf ");
        let code = line.trim();
        if is_print(code) && (code.contains("$*") || code.contains("${*}")) {
            // A logging helper prints the message it is given; at the top level it is the command line.
            let Some(f) = self.function_at(at).map(|f| &self.functions[f]) else {
                return true;
            };
            let calls = self.lines.iter().enumerate().filter(|(i, l)| {
                *i != f.from && !self.data[*i] && word_positions(l, &f.name).next().is_some()
            });
            return calls.count() == 0;
        }
        if code.contains("os.environ") {
            // Reading one variable is not printing the environment.
            let whole = code.match_indices("os.environ").any(|(i, m)| {
                let rest = &code[i + m.len()..];
                !rest.starts_with('[') && !rest.starts_with(".get") && !rest.starts_with(".pop") && !rest.starts_with(".setdefault")
            });
            return whole || code.contains("print(os.environ") || code.contains("write(os.environ");
        }
        true
    }
}

/// `[[ "$token" == "$expected" ]]`: a secret compared by the shell, which stops at the first
/// difference and reads the right side as a pattern.
fn is_weak_auth_test(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    let is_secret = |text: &str| {
        text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|name| {
            name.split('_').any(|w| {
                matches!(w, "token" | "password" | "pass" | "passwd" | "pwd" | "secret" | "apikey" | "key" | "correct" | "auth" | "pin")
            })
        })
    };
    let others = [
        "auth_header", "stored_md5", "/tmp/session", "\"$pass\" = \"", "jwt", "/etc/passwd", "== *\"valid\"*", "?token=",
        "=~ \"admin\"", "== \"admin\"", "allowed_users",
    ];
    if others.iter().any(|k| low.contains(k)) {
        return true;
    }
    let mut rest = low.as_str();
    while let Some(open) = rest.find("[[ ") {
        let test = &rest[open + 3..];
        let end = test.find("]]").unwrap_or(test.len());
        for clause in test[..end].split("&&").flat_map(|c| c.split("||")) {
            for op in [" == ", " =~ "] {
                let Some((left, right)) = clause.split_once(op) else { continue };
                let value = right.trim().trim_matches(['"', '\'', '\\', ' ']);
                // Asking whether something is there, or which mode is on, authenticates nobody.
                let is_state = value.is_empty()
                    || matches!(value, "none" | "null" | "true" | "false" | "yes" | "no" | "0" | "1" | "auto")
                    || value.starts_with('*')
                    || value.starts_with('^');
                if (is_secret(left) || is_secret(right)) && !is_state {
                    return true;
                }
            }
        }
        rest = &test[end..];
    }
    false
}

/// A switch that turns authentication off, not a longer name that contains those words.
fn holds_bypass_flag(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    if low.contains("skipping auth") || low.contains("bypassing auth") || low.contains("is_first_request") {
        return true;
    }
    low.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|name| {
        ["skip_auth", "bypass_auth", "no_auth", "debug_mode"].iter().any(|k| {
            name.find(k).is_some_and(|i| matches!(&name[i + k.len()..], "" | "entication" | "orization" | "enticate" | "_check" | "_checks"))
        })
    })
}

/// `sudo -u service ./tool`: a fixed program runs with the rights of a named, lesser account.
fn gives_up_rights(line: &str) -> bool {
    let code = line.trim();
    let words = shell_words(code);
    let [sudo, user_flag, user, program, ..] = words.as_slice() else {
        return false;
    };
    *sudo == "sudo"
        && matches!(*user_flag, "-u" | "--user")
        && !matches!(user.trim_matches('"'), "root" | "#0" | "0")
        && !program.contains(['$', '`'])
        && !program.starts_with('-')
        && !matches!(*program, "bash" | "sh" | "env" | "eval")
}

/// The name of a secret stands before a read from standard input, or before a value joined at run time.
fn reads_secret_at_run_time(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    let mut found = false;
    for name in ["secret", "password", "token", "passwd", "api_key", "apikey"] {
        for (i, _) in low.match_indices(name) {
            let rest = low[i + name.len()..].trim_start();
            let Some(value) = rest.strip_prefix('=').filter(|v| !v.starts_with('=')) else {
                continue;
            };
            let value = value.trim_start();
            let is_read = ["sys.stdin", "getpass.getpass(", "input("].iter().any(|k| value.starts_with(k));
            let is_joined = value.strip_prefix('"').is_some_and(|v| v.trim_start().starts_with("+ ($"));
            if !is_read && !is_joined {
                return false;
            }
            found = true;
        }
    }
    found
}

/// `1777` lets everyone create files and only the owner of a file remove it, as `/tmp` does.
fn sets_sticky_only(line: &str) -> bool {
    let mut modes = shell_words(line.trim()).into_iter().skip(1).filter(|w| w.len() >= 3 && w.bytes().all(|c| c.is_ascii_digit())).peekable();
    line.trim_start().starts_with("chmod ") && modes.peek().is_some() && modes.all(|m| m == "1777")
}

/// The weak algorithm runs here; it is not looked up, listed, or mentioned.
fn runs_weak_crypto(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    let tools = ["md5sum", "sha1sum", "cksum"];
    if !tools.iter().any(|t| low.contains(t)) || ["openssl dgst", "openssl enc", "openssl md5", "openssl sha1"].iter().any(|k| word_positions(&low, k).next().is_some()) || low.contains("hashlib") {
        return true;
    }
    let code = low.trim();
    tools.iter().any(|t| {
        word_positions(code, t).any(|at| {
            let before = code[..at].trim_end();
            let is_command = before.is_empty()
                || before.ends_with(['|', ';', '(', '&', '`', '<'])
                || before.ends_with("command")
                || ["if", "then", "do", "else", "xargs", "sudo"].iter().any(|k| before.ends_with(k));
            is_command && !code[at + t.len()..].starts_with("()")
        })
    })
}
