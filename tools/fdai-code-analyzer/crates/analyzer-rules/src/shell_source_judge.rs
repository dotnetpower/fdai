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
        let mut in_single = false;
        for (i, &line) in lines.iter().enumerate() {
            if let Some((end, is_shell)) = heredoc {
                data[i] = !is_shell;
                if line.trim() == end {
                    heredoc = None;
                }
                continue;
            }
            data[i] = in_single;
            let (mut double, mut skip) = (false, false);
            let mut before = ' ';
            for c in line.chars() {
                match c {
                    _ if skip => skip = false,
                    '\\' if !in_single => skip = true,
                    '\'' if !double => in_single = !in_single,
                    '"' if !in_single => double = !double,
                    '#' if !in_single && !double && before.is_whitespace() => break,
                    _ => {}
                }
                before = c;
            }
            if data[i] {
                continue;
            }
            if let Some(end) = heredoc_delimiter(line).filter(|_| !line.trim_start().starts_with('#')) {
                // The body runs as shell when it is fed to one or written to a script.
                let is_shell = line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
                    .any(|w| matches!(w, "bash" | "sh" | "ssh" | "eval") || w.ends_with(".sh"));
                heredoc = Some((end, is_shell));
                in_single = false;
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
            "shell-weak-crypto" => runs_weak_crypto(line),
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
        paths.iter().any(|p| {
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

    /// In a directory everyone can write to, or a file whose existence is the lock.
    fn is_shared_or_lock(&self, path: &str, scope: Option<usize>) -> bool {
        let is_shared = |t: &str| ["/tmp/", "/var/", "/dev/shm/", "/etc/", "/run/"].iter().any(|d| t.contains(d));
        let is_lock = |t: &str| {
            t.to_ascii_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|w| matches!(w, "lock" | "lockfile" | "pid" | "pidfile"))
        };
        is_shared(path)
            || is_lock(path)
            || expansions(path).iter().any(|n| {
                self.values_of(n, scope).into_iter().flatten().any(|v| (is_shared(v) && !v.contains("mktemp")) || is_lock(v))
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
        from_environment || self.any_external(&expansions(&text), at)
    }

    fn runs_external_code(&self, line: &str, at: usize) -> bool {
        let code = line.trim();
        let sourced = code.strip_prefix("source ").or_else(|| code.strip_prefix(". "));
        sourced.is_none_or(|path| {
            let path = expanded_part(path);
            let names = expansions(&path);
            let scope = self.function_at(at);
            let downloaded = self.lines[..at].iter().any(|l| {
                (l.contains("curl ") || l.contains("wget ")) && names.iter().any(|n| word_positions(l, n).next().is_some())
            });
            downloaded || names.iter().any(|n| self.name_is_external(n, scope, &mut Trace { strict: true, ..Trace::default() }))
        })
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

/// The weak algorithm runs here; it is not looked up, listed, or mentioned.
fn runs_weak_crypto(line: &str) -> bool {
    let low = line.to_ascii_lowercase();
    let tools = ["md5sum", "sha1sum", "cksum"];
    if !tools.iter().any(|t| low.contains(t)) || ["openssl dgst", "openssl enc", "openssl md5", "openssl sha1"].iter().any(|k| low.contains(k)) || low.contains("hashlib") {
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
