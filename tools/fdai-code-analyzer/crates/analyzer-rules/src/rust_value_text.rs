// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the source text of one Rust function to decide where a value placed into a query comes
//! from: a constant, a number, an escaping helper, or text nobody has quoted.
//!
//! The taint passes know that a string reaches a `format!`; they do not know whether the string is
//! SQL at all, nor whether the interpolated value was quoted on the line above. Both questions are
//! answered here from the text, and every construct that is not understood counts as unquoted.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::ThreadId;

use analyzer_edb::{CodeEdb, EdbNode, NodeKind};

/// Nested expressions and bindings followed before a value is given up as unknown.
const MAX_DEPTH: u8 = 24;
/// Expressions looked at per question; what is left after that counts as unquoted.
const MAX_STEPS: u32 = 6_000;
/// A name called more often than this is too common to judge from its callers.
const MAX_CALL_SITES: usize = 64;
/// Callers of callers followed to learn what a parameter holds.
const MAX_CALLER_HOPS: u8 = 3;

pub(crate) fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// End offset of the string or char literal that starts at `at`, if one does.
fn literal_end(s: &str, at: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = at;
    if b.get(i) == Some(&b'b') && matches!(b.get(i + 1), Some(b'"' | b'r' | b'\'')) {
        i += 1;
    }
    if b.get(i) == Some(&b'r') && matches!(b.get(i + 1), Some(b'"' | b'#')) {
        let hashes = b[i + 1..].iter().take_while(|&&c| c == b'#').count();
        if b.get(i + 1 + hashes) != Some(&b'"') {
            return None;
        }
        let from = i + 2 + hashes;
        let close = format!("\"{}", "#".repeat(hashes));
        return Some(s.get(from..)?.find(&close).map_or(s.len(), |n| from + n + close.len()));
    }
    match b.get(i) {
        Some(b'"') => {
            i += 1;
            while i < b.len() {
                match b[i] {
                    b'\\' => i += 2,
                    b'"' => return Some(i + 1),
                    _ => i += 1,
                }
            }
            Some(b.len())
        }
        Some(b'\'') => {
            if b.get(i + 1) == Some(&b'\\') {
                let close = s.get(i + 3..)?.find('\'')?;
                return Some(i + 3 + close + 1);
            }
            // `'a` without a closing quote right after one character is a lifetime.
            let c = s.get(i + 1..)?.chars().next()?;
            (b.get(i + 1 + c.len_utf8()) == Some(&b'\'')).then(|| i + 2 + c.len_utf8())
        }
        _ => None,
    }
}

/// `literal_end` that does not mistake the tail of an identifier (`color"`) for a prefix.
pub(crate) fn literal_at(s: &str, at: usize) -> Option<usize> {
    let b = s.as_bytes();
    if matches!(b[at], b'b' | b'r') && at > 0 && is_word(b[at - 1]) {
        return None;
    }
    literal_end(s, at)
}

/// Drops comments and every space that does not separate two words.
#[must_use]
pub fn compact_rust(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut gap = false;
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            gap = true;
            i += 1;
            continue;
        }
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            i += src[i..].find('\n').unwrap_or(b.len() - i);
            continue;
        }
        if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
            i += src[i..].find("*/").map_or(b.len() - i, |n| n + 2);
            gap = true;
            continue;
        }
        if gap && is_word(b[i]) && out.as_bytes().last().is_some_and(|&c| is_word(c)) {
            out.push(' ');
        }
        gap = false;
        let end = literal_at(src, i).unwrap_or_else(|| {
            i + src[i..].chars().next().map_or(1, char::len_utf8)
        });
        out.push_str(&src[i..end.min(src.len())]);
        i = end;
    }
    out
}

/// Length of the expression at the start of `s`: up to a closing bracket or one of `stops`.
pub(crate) fn expr_len(s: &str, stops: &[u8]) -> usize {
    let b = s.as_bytes();
    let (mut i, mut depth) = (0usize, 0usize);
    while i < b.len() {
        if let Some(end) = literal_at(s, i) {
            i = end;
            continue;
        }
        // A bracket or a quote in a comment, `// 1) the caller's id`, is not code.
        if b[i] == b'/' && matches!(b.get(i + 1), Some(b'/' | b'*')) {
            let end = if b[i + 1] == b'/' { s[i..].find('\n') } else { s[i..].find("*/").map(|n| n + 2) };
            i = end.map_or(b.len(), |n| i + n);
            continue;
        }
        match b[i] {
            c if depth == 0 && stops.contains(&c) => return i,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => return i,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

pub(crate) fn split_top(s: &str, sep: u8) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    loop {
        let n = expr_len(rest, &[sep]);
        let part = rest[..n].trim();
        if !part.is_empty() {
            out.push(part);
        }
        if rest.as_bytes().get(n) != Some(&sep) {
            return out;
        }
        rest = &rest[n + 1..];
    }
}

pub(crate) fn literal_body(lit: &str) -> &str {
    let from = lit.find('"').map_or(0, |i| i + 1);
    let to = lit.rfind('"').unwrap_or(lit.len()).max(from);
    &lit[from..to]
}

/// Argument text of every `name!(..)` in compacted `s`.
fn macro_calls<'s>(s: &'s str, name: &str) -> Vec<&'s str> {
    let needle = format!("{name}!");
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if let Some(end) = literal_at(s, i) {
            i = end;
            continue;
        }
        if s.is_char_boundary(i)
            && s[i..].starts_with(&needle)
            && (i == 0 || !is_word(b[i - 1]))
            && matches!(b.get(i + needle.len()), Some(b'(' | b'[' | b'{'))
        {
            let from = i + needle.len() + 1;
            out.push(&s[from..from + expr_len(&s[from..], &[])]);
            i = from;
            continue;
        }
        i += 1;
    }
    out
}

/// True when `text` is an SQL statement or clause rather than a sentence that uses the same words.
#[must_use]
pub fn is_sql_text(text: &str) -> bool {
    let flat = text.replace("\\n", " ").replace("\\\"", "\"").replace('\\', " ");
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    let start = flat.trim_start_matches(['(', ' ', ',', ';']);
    // Keywords are written in one case; `Select an item from ..` is a sentence.
    [start.to_owned(), start.to_ascii_uppercase()].iter().zip([true, false]).any(|(t, as_is)| {
        if !as_is && start.split(' ').next().is_some_and(|w| w.chars().any(|c| c.is_ascii_uppercase())) {
            return false;
        }
        let begins = |k: &str| t.starts_with(k);
        let has = |k: &str| t.contains(k);
        let statement = (begins("SELECT ") && (has(" FROM ") || has("{") || has("(")))
            || begins("INSERT INTO ")
            || begins("DELETE FROM ")
            || begins("MERGE INTO ")
            || begins("REPLACE INTO ")
            || (begins("UPDATE ") && has(" SET "))
            || (begins("WITH ") && has(" AS ("))
            || (["CREATE ", "ALTER ", "DROP ", "TRUNCATE ", "GRANT ", "REVOKE "].iter().any(|k| begins(k))
                && [" TABLE", " INDEX", " VIEW", " SCHEMA", " DATABASE", " ROLE", " ON ", " USER"]
                    .iter()
                    .any(|k| has(k)));
        if statement {
            return true;
        }
        let clause = ["AND ", "OR ", "WHERE ", "HAVING ", "ORDER BY ", "GROUP BY ", "LIMIT ", "SET ", "VALUES ", "UNION "]
            .iter()
            .any(|k| begins(k) || (as_is && has(&format!(" {k}"))));
        clause
            && ["={", "= {", "='{", "= '{", "LIKE '", "LIKE {", "IN ({", "IN {", "BY {", "LIMIT {", "OFFSET {", "({"]
                .iter()
                .any(|k| has(k))
    }) || (flat.contains("SELECT ") && flat.contains(" FROM "))
        || flat.contains("INSERT INTO ")
        || flat.contains("DELETE FROM ")
        || flat.contains(" LIKE '")
        // `status = '{}'`: a quoted value compared with a column.
        || (flat.contains("= '{") && !flat.contains(['<', ':']))
}

/// True when the first text in a log call writes every value with `{:?}`. That form shows a line
/// break as `\n`, so a value cannot start a log line of its own.
#[must_use]
pub fn logs_escaped_values(code: &str) -> bool {
    let Some(text) = (0..code.len()).find_map(|at| literal_at(code, at).map(|end| literal_body(&code[at..end]))) else {
        return false;
    };
    let text = text.replace("{{", "").replace("}}", "");
    let mut values = text.split('{').skip(1).peekable();
    values.peek().is_some() && values.all(|rest| rest.split('}').next().is_some_and(|value| value.ends_with(":?")))
}

/// True when `code` contains a string literal that is SQL.
#[must_use]
pub fn holds_sql(code: &str) -> bool {
    let mut i = 0usize;
    while i < code.len() {
        if let Some(end) = code.is_char_boundary(i).then(|| literal_at(code, i)).flatten() {
            if is_sql_text(literal_body(&code[i..end.min(code.len())])) {
                return true;
            }
            i = end;
        } else {
            i += 1;
        }
    }
    false
}

/// True when the function name states that it returns a quoted or escaped value.
fn is_escaping_helper(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let undo = n.contains("unescape") || n.contains("unquote");
    !undo && (n.contains("escape") || n.contains("quote") || n.contains("sql_literal") || n.contains("array_literal"))
}

/// Integer types, also borrowed or optional.
pub(crate) fn is_number_type(ty: &str) -> bool {
    let t = ty.trim_start_matches('&');
    let t = t.strip_prefix("Option<").map_or(t, |r| r.trim_end_matches('>'));
    matches!(
        t,
        "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32" | "i64" | "i128" | "isize"
    )
}

/// `plain_enums` holds the enums whose variants carry no data: their text is written in the program.
fn is_inert_type(ty: &str, plain_enums: &BTreeSet<String>) -> bool {
    let is_inert_type = |ty: &str| is_inert_type(ty, plain_enums);
    let t = ty.trim_start_matches('&').trim();
    let t = t.strip_prefix("mut ").unwrap_or(t);
    if t.starts_with("'static str") {
        return true;
    }
    if let Some(parts) = t.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        return !parts.is_empty() && split_types(parts).iter().all(|p| is_inert_type(p));
    }
    if let Some(item) = t.strip_prefix('[') {
        return is_inert_type(&item[..item.find([';', ']']).unwrap_or(item.len())]);
    }
    if let Some(ok) = t.strip_prefix("Result<") {
        return split_types(ok.strip_suffix('>').unwrap_or(ok)).first().is_some_and(|p| is_inert_type(p));
    }
    for wrap in ["Option<", "Vec<"] {
        if let Some(inner) = t.strip_prefix(wrap) {
            return is_inert_type(inner.strip_suffix('>').unwrap_or(inner));
        }
    }
    let name = t.rsplit("::").next().unwrap_or(t).split('<').next().unwrap_or(t);
    plain_enums.contains(name) || matches!(
        name,
        "bool" | "f32" | "f64" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32"
            | "i64" | "i128" | "isize" | "Uuid" | "DateTime" | "NaiveDate" | "NaiveDateTime" | "Duration"
    )
}

/// Names of the enums whose variants carry no data. A struct or another enum of the same name spoils it.
fn plain_enums(files: &[&str]) -> BTreeSet<String> {
    let mut plain = BTreeSet::new();
    let mut other = BTreeSet::new();
    let word = |s: &str| s.bytes().take_while(|b| is_word(*b)).count();
    for src in files {
        for keyword in ["enum ", "struct ", "type "] {
            for (at, _) in src.match_indices(keyword) {
                let line = &src[src[..at].rfind('\n').map_or(0, |i| i + 1)..at];
                if line.contains("//") || (at > 0 && is_word(src.as_bytes()[at - 1])) {
                    continue;
                }
                let rest = &src[at + keyword.len()..];
                let name = &rest[..word(rest)];
                if name.is_empty() {
                    continue;
                }
                let body = rest[name.len()..].trim_start().strip_prefix('{');
                let no_data = keyword == "enum " && body.is_some_and(|b| {
                    let variants = compact_rust(&b[..expr_len(b, &[])]);
                    split_top(&variants, b',').iter().all(|v| {
                        // `#[serde(..)] Name = 3`
                        let mut v = *v;
                        while let Some(attribute) = v.strip_prefix("#[") {
                            v = attribute.get(expr_len(attribute, &[]) + 1..).unwrap_or("").trim_start();
                        }
                        let tail = &v[word(v)..];
                        tail.is_empty() || tail.starts_with('=')
                    })
                });
                if no_data { &mut plain } else { &mut other }.insert(name.to_owned());
            }
        }
    }
    plain.retain(|name| !other.contains(name));
    plain
}

/// Length of the type at the start of `s`: up to a separator outside of `<..>` and brackets.
fn type_len(s: &str) -> usize {
    let b = s.as_bytes();
    let mut depth = 0usize;
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' if i > 0 && b[i - 1] == b'-' => {}
            b'>' | b')' | b']' if depth > 0 => depth -= 1,
            b'>' | b')' | b']' | b'=' | b',' | b';' | b'|' | b'{' if depth == 0 => return i,
            _ => {}
        }
    }
    s.len()
}

fn split_types(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let n = type_len(rest);
        out.push(&rest[..n]);
        rest = rest.get(n + 1..).unwrap_or("");
    }
    out
}

/// The named function around `scope`; a closure sees the bindings of the function it is written in.
#[must_use]
pub fn named_function(edb: &CodeEdb, scope: u32) -> Option<&EdbNode> {
    let mut f = edb.nodes.get(scope as usize)?;
    for _ in 0..MAX_DEPTH {
        if edb.sym(f.type_name) != "Closure" {
            break;
        }
        f = edb.nodes.get(f.enclosing_fn as usize)?;
    }
    (f.kind == NodeKind::Function).then_some(f)
}

/// What a function returns, as far as quoting is concerned.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Returned {
    /// A number, constant text, or a value the function quotes or validates itself.
    Inert,
    /// Text that is as good as these arguments: bit `i` stands for the parameter `i` after `self`.
    AsArguments(u64),
    Unknown,
}

/// Declarations of all Rust files in the scan, indexed on first use.
pub struct RustFacts<'s> {
    files: Vec<&'s str>,
    /// Directory that holds the submodules of each file, where paths are known.
    modules: Vec<&'s str>,
    index: OnceLock<FactIndex>,
    returned: Mutex<BTreeMap<ResultKey, Returned>>,
    /// Functions each thread is judging right now.
    judging: Mutex<HashMap<ThreadId, Judging>>,
    /// Function name to the file number and offset of each call.
    callers: OnceLock<BTreeMap<String, Vec<(usize, usize)>>>,
}

/// Markup or SQL, scope of the definitions, function name.
type ResultKey = (bool, Option<usize>, String);

#[derive(Default)]
struct Judging {
    open: Vec<ResultKey>,
    /// Outermost open function whose unfinished result was needed since it was opened.
    needed: Option<usize>,
}

#[derive(Default)]
struct FactIndex {
    /// Function name to the file number and offset of each definition.
    functions: BTreeMap<String, Vec<(usize, usize)>>,
    /// Struct fields declared with a numeric type and nowhere with a text type.
    inert_fields: BTreeSet<String>,
    /// Every other declared struct field.
    text_fields: BTreeSet<String>,
    /// Whether each `Type.field` holds only numbers and constant text, in every struct of that name.
    typed_fields: BTreeMap<String, bool>,
    /// Enums without data in any variant, where no other type of the scan has the same name.
    plain_enums: BTreeSet<String>,
    /// Names of the files that another file takes in with `include!`.
    included: BTreeSet<String>,
}

impl<'s> RustFacts<'s> {
    #[must_use]
    pub fn new(edb: &'s CodeEdb) -> Self {
        let (modules, files) = edb
            .file_sources
            .iter()
            .map(|(&f, src)| (edb.sym(f), src.as_str()))
            .chain(edb.context_sources.iter().map(|(path, src)| (path.as_str(), src.as_str())))
            .filter_map(|(path, src)| Some((path.strip_suffix(".rs")?, src)))
            .map(|(path, src)| (path.strip_suffix("/mod").unwrap_or(path), src))
            .unzip();
        Self { modules, ..Self::of_files(files) }
    }

    #[must_use]
    pub fn of_files(files: Vec<&'s str>) -> Self {
        Self { files, modules: Vec::new(), index: OnceLock::new(), returned: Mutex::default(), judging: Mutex::default(), callers: OnceLock::new() }
    }

    fn index(&self) -> &FactIndex {
        self.index.get_or_init(|| {
            let mut out = FactIndex { plain_enums: plain_enums(&self.files), ..FactIndex::default() };
            let mut text_fields: BTreeSet<String> = BTreeSet::new();
            for (n, src) in self.files.iter().enumerate() {
                for (at, m) in src.match_indices("include!(\"") {
                    let path = src[at + m.len()..].split('"').next().unwrap_or("");
                    out.included.insert(path.rsplit('/').next().unwrap_or(path).to_owned());
                }
                for (at, _) in src.match_indices("fn ") {
                    if at > 0 && is_word(src.as_bytes()[at - 1]) {
                        continue;
                    }
                    let name: String =
                        src[at + 3..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    if !name.is_empty() {
                        out.functions.entry(name).or_default().push((n, at));
                    }
                }
                for (at, _) in src.match_indices("struct ") {
                    let rest = &src[at..];
                    let Some(open) = rest.find(['{', ';', '(']).filter(|&o| rest[o..].starts_with('{')) else {
                        continue;
                    };
                    let body = compact_rust(&rest[open + 1..open + 1 + expr_len(&rest[open + 1..], &[])]);
                    let owner: String =
                        rest["struct ".len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    for field in split_top(&body, b',') {
                        // Attributes end in `]`, visibility in a space or `)`.
                        let Some((head, ty)) = field.split_once(':') else { continue };
                        let name = head.rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap_or("");
                        let inert = is_inert_type(ty, &out.plain_enums);
                        out.typed_fields.entry(format!("{owner}.{name}")).and_modify(|v| *v &= inert).or_insert(inert);
                        if inert {
                            out.inert_fields.insert(name.to_owned());
                        } else {
                            text_fields.insert(name.to_owned());
                        }
                    }
                }
            }
            out.inert_fields.retain(|f| !text_fields.contains(f));
            out.text_fields = text_fields;
            out
        })
    }

    fn is_inert_type(&self, ty: &str) -> bool {
        is_inert_type(ty, &self.index().plain_enums)
    }

    /// The scan holds a function of this name.
    pub(crate) fn defines(&self, name: &str) -> bool {
        self.index().functions.contains_key(name)
    }

    /// Definitions a plain call `name(..)` in `file` can mean: the file's own function hides any
    /// other, then those of its parent module. Without either, every one of that name.
    fn definitions(&self, file: Option<usize>, name: &str) -> (Option<usize>, Vec<(usize, usize)>) {
        let all = self.index().functions.get(name).map_or(&[][..], Vec::as_slice);
        let of = |f: usize| all.iter().copied().filter(|d| d.0 == f).collect::<Vec<_>>();
        if let Some(f) = file {
            let own = of(f);
            if !own.is_empty() {
                return (file, own);
            }
            let parent = self.modules.get(f).and_then(|m| m.rsplit_once('/')).map(|(dir, _)| dir);
            if let Some(p) = parent.and_then(|dir| self.modules.iter().position(|m| *m == dir)) {
                let own = of(p);
                if !own.is_empty() {
                    return (Some(p), own);
                }
            }
            // An imported helper is most likely one of the same crate.
            let krate = |f: usize| self.modules.get(f).and_then(|m| m.rfind("/src/").map(|i| &m[..i]));
            if let Some(home) = krate(f) {
                let near: Vec<_> = all.iter().copied().filter(|d| krate(d.0) == Some(home)).collect();
                if let (Some(first), true) = (near.first(), near.len() < all.len()) {
                    // The number only tells this set apart from the file's own definitions.
                    return (Some(self.files.len() + first.0), near);
                }
            }
        }
        (None, all.to_vec())
    }

    /// `is_guid(x)`: every function of this name accepts only text made of digits, letters and dashes.
    fn accepts_only_words(&self, file: Option<usize>, name: &str) -> bool {
        let (_, all) = self.definitions(file, name);
        !all.is_empty() && all.iter().all(|&(f, at)| {
            let text = FnText::at_offset(self, self.files[f], at).body;
            text.split_once('{').is_some_and(|(head, block)| head.ends_with("->bool") && !block.contains("||") && allows_only_words(block))
        })
    }

    fn returned_by(&self, html: bool, file: Option<usize>, name: &str) -> Returned {
        let lock = || self.returned.lock().unwrap_or_else(PoisonError::into_inner);
        let (scope, definitions) = self.definitions(file, name);
        let key = (html, scope, name.to_owned());
        if let Some(&known) = lock().get(&key) {
            return known;
        }
        // A recursive function adds nothing to its own result; one still open is judged as unknown.
        let thread = std::thread::current().id();
        let judging = || self.judging.lock().unwrap_or_else(PoisonError::into_inner);
        let own = {
            let mut all = judging();
            let mine = all.entry(thread).or_default();
            if let Some(i) = mine.open.iter().position(|k| *k == key) {
                mine.needed = Some(mine.needed.map_or(i, |n| n.min(i)));
                return Returned::Unknown;
            }
            mine.open.push(key.clone());
            mine.open.len() - 1
        };
        let mut verdict = Returned::Unknown;
        for (i, &(file, at)) in definitions.iter().enumerate() {
            let one = self.returned_by_definition(html, self.files[file], at);
            verdict = match (i, verdict, one) {
                (0, _, v) => v,
                (_, Returned::Unknown, _) | (_, _, Returned::Unknown) => Returned::Unknown,
                (_, Returned::AsArguments(a), Returned::AsArguments(b)) => Returned::AsArguments(a | b),
                (_, Returned::AsArguments(a), _) | (_, _, Returned::AsArguments(a)) => Returned::AsArguments(a),
                _ => Returned::Inert,
            };
        }
        // A verdict that leaned on an unfinished outer function holds only for this way in.
        let final_verdict = {
            let mut all = judging();
            let mine = all.entry(thread).or_default();
            mine.open.pop();
            let settled = mine.needed.is_none_or(|n| n >= own);
            if settled {
                mine.needed = None;
            }
            settled
        };
        if final_verdict {
            lock().insert(key, verdict);
        }
        verdict
    }

    fn returned_by_definition(&self, html: bool, src: &'s str, at: usize) -> Returned {
        let f = FnText::at_offset(self, src, at);
        f.html.set(html);
        let Some(open) = f.body.find('{') else {
            return Returned::Unknown;
        };
        let (header, block) = f.body.split_at(open);
        if header.rsplit_once("->").is_some_and(|(_, ty)| self.is_inert_type(ty)) {
            return Returned::Inert;
        }
        let escapes = if html { block.contains("&lt;") } else { doubles_quotes(block) };
        if escapes || allows_only_words(block) {
            return Returned::Inert;
        }
        let mut results = branch_values(block).unwrap_or_default();
        results.extend(block.match_indices("return ").map(|(i, _)| {
            let v = &block[i + 7..];
            &v[..expr_len(v, b";,")]
        }));
        results.retain(|r| !r.starts_with("Err("));
        if results.is_empty() {
            return Returned::Unknown;
        }
        if results.iter().all(|r| f.inert(r, 1)) {
            return Returned::Inert;
        }
        let params = header.find('(').map_or("", |i| &header[i + 1..]);
        let params = &params[..expr_len(params, &[])];
        let names: Vec<&str> = split_top(params, b',')
            .into_iter()
            .filter_map(|p| p.split_once(':').map(|(name, _)| name.strip_prefix("mut ").unwrap_or(name)))
            .collect();
        let inert_given = |raw: Option<usize>| {
            *f.open.borrow_mut() = names.iter().enumerate().filter(|(i, _)| Some(*i) != raw).map(|(_, n)| (*n).to_owned()).collect();
            f.steps.set(0);
            results.iter().all(|r| f.inert(r, 1))
        };
        if !inert_given(None) {
            return Returned::Unknown;
        }
        let needed = (0..names.len().min(64)).filter(|&i| !inert_given(Some(i))).fold(0, |mask, i| mask | (1 << i));
        Returned::AsArguments(needed)
    }

    /// Calls of `name` anywhere in the scan. Empty when there are none or too many to look at.
    fn callers_of(&self, name: &str) -> &[(usize, usize)] {
        let all = self.callers.get_or_init(|| {
            let known = &self.index().functions;
            let mut out: BTreeMap<String, Vec<(usize, usize)>> = known.keys().map(|k| (k.clone(), Vec::new())).collect();
            for (n, src) in self.files.iter().enumerate() {
                let mut line_start = 0;
                for line in src.split_inclusive('\n') {
                    for (open, _) in line.match_indices('(') {
                        // `read::<Record>(..)` is a call of `read`.
                        let end = name_end(&line[..open]);
                        let at = line.as_bytes()[..end].iter().rposition(|&c| !is_word(c)).map_or(0, |i| i + 1);
                        let name = &src[line_start + at..line_start + end];
                        // Short names (`get`, `query`) are shared by too many types to tell callers apart.
                        if name.len() < 6
                            || line[..at].ends_with("fn ")
                            || line[..at].contains("//")
                        {
                            continue;
                        }
                        let Some(sites) = out.get_mut(name) else { continue };
                        if sites.len() <= MAX_CALL_SITES {
                            sites.push((n, line_start + at));
                        }
                    }
                    line_start += line.len();
                }
            }
            out.retain(|_, sites| sites.len() <= MAX_CALL_SITES);
            out
        });
        all.get(name).map_or(&[], Vec::as_slice)
    }
}

/// Length of `'a, T: Into<String>>`, the generics after their `<`, with the closing `>`.
fn expr_len_of_generics(s: &str) -> usize {
    let mut depth = 1usize;
    for (i, c) in s.bytes().enumerate() {
        match c {
            b'<' => depth += 1,
            b'>' if i > 0 && s.as_bytes()[i - 1] == b'-' => {}
            b'>' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    s.len()
}

/// Where the function name ends in `text`, which stops before the `(` of a call.
fn name_end(text: &str) -> usize {
    if !text.ends_with('>') {
        return text.len();
    }
    let mut depth = 0usize;
    for (i, c) in text.bytes().enumerate().rev() {
        match c {
            b'>' if i > 0 && text.as_bytes()[i - 1] == b'-' => {}
            b'>' => depth += 1,
            b'<' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return if text[..i].ends_with("::") { i - 2 } else { text.len() };
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// `x.chars().all(|c| c.is_ascii_alphanumeric() || ..)`: a value that passed cannot leave a quoted
/// string or start another token.
fn allows_only_words(compact: &str) -> bool {
    compact.match_indices(".all(").any(|(i, m)| {
        let test = &compact[i + m.len()..];
        let test = &test[..expr_len(test, &[])];
        ["is_ascii_alphanumeric", "is_ascii_hexdigit", "is_ascii_digit", "is_ascii_lowercase"]
            .iter()
            .any(|k| test.contains(k))
            && !test.contains("'\\''")
            && !test.contains("b'\\''")
    })
}

/// One function (and its file) in compacted form.
pub struct FnText<'s> {
    body: String,
    facts: &'s RustFacts<'s>,
    /// Number of the file in `facts`.
    file: Option<usize>,
    /// Offset of the function's `fn` in its file.
    from: usize,
    steps: Cell<u32>,
    caller_hops: u8,
    /// Values have to be safe inside markup instead of inside a SQL statement.
    html: Cell<bool>,
    open: RefCell<Vec<String>>,
    /// Names whose outer meaning is an unquoted parameter while a shadowing `let` is resolved.
    raw: RefCell<Vec<String>>,
    /// Offset of the judged statement in `body`. A `let` after it binds another variable.
    use_at: Cell<usize>,
}

impl<'s> FnText<'s> {
    /// Text of the function whose header is at `fn_line` (1-based) of `file_src`.
    #[must_use]
    pub fn at_line(facts: &'s RustFacts<'s>, file_src: &str, fn_line: u32) -> Self {
        let from: usize = file_src
            .split_inclusive('\n')
            .take(fn_line.saturating_sub(1) as usize)
            .map(str::len)
            .sum();
        Self::at_offset(facts, file_src, from)
    }

    fn at_offset(facts: &'s RustFacts<'s>, file_src: &str, from: usize) -> Self {
        let rest = &file_src[from..];
        let end = rest.find('{').map_or(rest.len(), |open| {
            (open + 2 + expr_len(&rest[open + 1..], &[])).min(rest.len())
        });
        let end = (end..=rest.len()).find(|&e| rest.is_char_boundary(e)).unwrap_or(rest.len());
        Self {
            body: compact_rust(&rest[..end]),
            facts,
            file: facts.files.iter().position(|f| std::ptr::eq(*f, file_src)),
            from: from + rest.find("fn ").unwrap_or(0),
            steps: Cell::new(0),
            caller_hops: 0,
            html: Cell::new(false),
            open: RefCell::new(Vec::new()),
            raw: RefCell::new(Vec::new()),
            use_at: Cell::new(usize::MAX),
        }
    }

    /// Runs `judge` for a statement at offset `at` of the body.
    fn seen_from<R>(&self, at: Option<usize>, judge: impl FnOnce() -> R) -> R {
        self.use_at.set(at.unwrap_or(usize::MAX));
        let out = judge();
        self.use_at.set(usize::MAX);
        out
    }

    /// Offset of `part` when it is a slice of the body.
    fn offset_in_body(&self, part: &str) -> Option<usize> {
        let from = (part.as_ptr() as usize).checked_sub(self.body.as_ptr() as usize)?;
        (from + part.len() <= self.body.len()).then_some(from)
    }

    /// The function around offset `at`.
    fn enclosing(facts: &'s RustFacts<'s>, file_src: &str, at: usize) -> Option<Self> {
        file_src[..at].rmatch_indices("fn ").take(8).find_map(|(from, _)| {
            let open = from + file_src[from..].find('{')?;
            (open < at && open + 1 + expr_len(&file_src[open + 1..], &[]) > at)
                .then(|| Self::at_offset(facts, file_src, from))
        })
    }

    /// True when `code` builds SQL text with `format!` around a value that was not quoted.
    #[must_use]
    pub fn formats_unquoted_sql(&self, code: &str) -> bool {
        self.steps.set(0);
        let code = compact_rust(code);
        self.format_calls(&code).into_iter().any(|call| {
            let args = split_top(call, b',');
            args.first().is_some_and(|f| is_sql_text(literal_body(f)))
                && !self.seen_from(self.offset_in_body(call), || self.format_is_inert(&args, 0))
        })
    }

    /// True when `code` ends in a call that gets a variable named `sql` or `query`, and nothing in
    /// that variable was taken unquoted from outside the function.
    #[must_use]
    pub fn passes_inert_statement(&self, code: &str) -> bool {
        let code = compact_rust(code);
        let call = code.trim_end_matches('?').trim_end_matches(".await");
        let Some((_, member)) = split_last_member(call) else {
            return false;
        };
        let args = member.split_once('(').and_then(|(_, a)| a.strip_suffix(')')).unwrap_or("");
        let mut statements = split_top(args, b',').into_iter().filter(|a| matches!(a.trim_start_matches('&'), "sql" | "query")).peekable();
        let once = self.body.find(call).filter(|&i| self.body.rfind(call) == Some(i));
        statements.peek().is_some()
            && statements.all(|s| {
                self.seen_from(once, || self.is_inert(s)) || self.is_validated_before(s.trim_start_matches('&'), once)
            })
    }

    /// True when `code` contains a `format!` whose literal is SQL.
    #[must_use]
    pub fn formats_sql(code: &str) -> bool {
        macro_calls(&compact_rust(code), "format")
            .into_iter()
            .any(|call| split_top(call, b',').first().is_some_and(|f| is_sql_text(literal_body(f))))
    }

    /// True when `code` writes markup with `format!` around a value that was not escaped for HTML.
    #[must_use]
    pub fn formats_unescaped_html(&self, code: &str) -> bool {
        self.steps.set(0);
        let code = compact_rust(code);
        let calls = self.format_calls(&code);
        self.html.set(true);
        let unescaped = calls.is_empty() || calls.into_iter().any(|call| !self.format_is_inert(&split_top(call, b','), 0));
        self.html.set(false);
        unescaped
    }

    /// Arguments of each `format!` in `code`. A snippet prints string literals without their
    /// escapes, so a quote inside one ends it early; the function's own text is used when it holds
    /// the same calls.
    fn format_calls<'a>(&'a self, code: &'a str) -> Vec<&'a str> {
        let printed = without_quoting(code);
        let own: Vec<&str> = macro_calls(&self.body, "format")
            .into_iter()
            .filter(|call| printed.contains(&format!("format!({}", without_quoting(call))))
            .collect();
        if !own.is_empty() && own.len() >= printed.matches("format!(").count() {
            own
        } else {
            macro_calls(code, "format")
        }
    }

    /// `validate_dml_sql(sql)?;` stands before the use: the function stops when the text is refused.
    fn is_validated_before(&self, name: &str, at: Option<usize>) -> bool {
        let before = &self.body[..at.unwrap_or(0)];
        [format!("({name})?;"), format!("(&{name})?;")].iter().any(|call| {
            before.match_indices(call.as_str()).any(|(i, _)| {
                let from = crate::rust_source_judge::word_start(&before[..i]);
                let check = &before[from..i];
                ["validate_", "check_", "ensure_", "verify_", "assert_"].iter().any(|v| check.starts_with(v))
                    && ["sql", "statement", "query", "identifier"].iter().any(|v| check.contains(v))
            })
        })
    }

    fn is_escaping(&self, name: &str) -> bool {
        if self.html.get() {
            let low = name.to_ascii_lowercase();
            ["escape", "esc_", "encode_text", "encode_safe", "encode_double_quoted", "sanitize"].iter().any(|k| low.contains(k)) && !low.contains("unescape") || low == "esc"
        } else {
            is_escaping_helper(name)
        }
    }

    /// `let quote = pg_quote_literal;` in this function, and no other `quote`.
    fn is_name_of_escaping_helper(&self, name: &str) -> bool {
        let start = format!("let {name}=");
        let mut lets = self.body.match_indices(&start);
        let (Some((at, _)), None) = (lets.next(), lets.next()) else { return false };
        let value = &self.body[at + start.len()..];
        let value = &value[..expr_len(value, b";")];
        value.bytes().all(|c| is_word(c) || c == b':') && self.is_escaping(value.rsplit("::").next().unwrap_or(value))
    }

    /// True when no part of the value of `expr` is text taken unquoted from outside the function.
    #[must_use]
    pub fn is_inert(&self, expr: &str) -> bool {
        self.steps.set(0);
        self.inert(&compact_rust(expr), 0)
    }

    /// `is_inert` for an argument of a call: bindings that follow the call do not reach it.
    #[must_use]
    pub fn is_inert_argument(&self, arg: &str) -> bool {
        let compact = compact_rust(arg);
        let once = self.body.find(&compact).filter(|&i| compact.len() > 12 && !self.body[i + 1..].contains(&compact));
        self.seen_from(once, || self.is_inert(arg))
    }

    fn format_is_inert(&self, args: &[&str], depth: u8) -> bool {
        let Some((lit, rest)) = args.split_first() else {
            return true;
        };
        if literal_at(lit, 0) != Some(lit.len()) {
            return self.inert(lit, depth + 1) && rest.iter().all(|a| self.inert(a, depth + 1));
        }
        let text = literal_body(lit).replace("{{", "").replace("}}", "");
        let named = |name: &str| {
            rest.iter().find_map(|a| a.strip_prefix(name)?.strip_prefix('=').filter(|v| !v.starts_with('=')))
        };
        let mut next = 0usize;
        for hole in text.split('{').skip(1) {
            let hole = hole.split('}').next().unwrap_or("");
            let name = hole.split(':').next().unwrap_or("").trim();
            let value = if name.is_empty() {
                next += 1;
                rest.get(next - 1).copied()
            } else if let Ok(index) = name.parse::<usize>() {
                rest.get(index).copied()
            } else {
                Some(named(name).unwrap_or(name))
            };
            if !value.is_some_and(|v| self.inert(v, depth + 1)) {
                return false;
            }
        }
        true
    }

    fn inert(&self, expr: &str, depth: u8) -> bool {
        let mut e = expr.trim().trim_start_matches(['&', '*']);
        e = e.strip_prefix("mut ").unwrap_or(e);
        e = e.strip_prefix("return ").unwrap_or(e).trim_end_matches('?');
        if e.is_empty() || matches!(e, "true" | "false" | "None" | "return" | "continue" | "break") {
            return true;
        }
        self.steps.set(self.steps.get() + 1);
        if depth > MAX_DEPTH || self.steps.get() > MAX_STEPS {
            return false;
        }
        let d = depth + 1;
        let b = e.as_bytes();
        if literal_at(e, 0) == Some(e.len()) {
            return true;
        }
        if b[0].is_ascii_digit() && b.iter().all(|&c| is_word(c) || c == b'.') {
            return true;
        }
        if b[0] == b'(' && expr_len(&e[1..], &[]) == e.len() - 2 {
            return split_top(&e[1..e.len() - 1], b',').iter().all(|p| self.inert(p, d));
        }
        if b[0] == b'[' && expr_len(&e[1..], &[]) == e.len() - 2 {
            return split_top(&e[1..e.len() - 1], b',').iter().all(|p| self.inert(p, d));
        }
        if ["include_str!(", "env!("].iter().any(|m| e.strip_prefix(m).is_some_and(|r| expr_len(r, &[]) + 1 == r.len())) {
            return true;
        }
        for mac in ["format!(", "vec![", "concat!("] {
            if let Some(rest) = e.strip_prefix(mac) {
                if expr_len(rest, &[]) + 1 == rest.len() {
                    let args = split_top(&rest[..rest.len() - 1], b',');
                    return if mac == "vec![" {
                        args.iter().all(|a| self.inert(a, d))
                    } else {
                        self.format_is_inert(&args, d)
                    };
                }
            }
        }
        if e.starts_with("if ") || e.starts_with("if(") || e.starts_with("if!") || e.starts_with("match ") || e.starts_with("match(") || b[0] == b'{' {
            if let Some(tails) = branch_values(e) {
                return tails.iter().all(|t| self.inert(t, d));
            }
        }
        // A comparison or a test is a yes or no.
        if ["&&", "||", "==", "!="].iter().any(|op| splits_at_top(e, op)) || b[0] == b'!' {
            return true;
        }
        for op in *b"+-*/%" {
            let terms = split_top(e, op);
            if terms.len() > 1 {
                return terms.iter().all(|p| self.inert(p, d));
            }
        }
        if let Some((_, ty)) = e.rsplit_once(" as ") {
            if self.facts.is_inert_type(ty) {
                return true;
            }
        }
        if let Some((recv, tail)) = split_last_member(e) {
            return self.member_is_inert(recv, tail, d);
        }
        if let Some(open) = e.find('(').filter(|&o| o > 0 && expr_len(&e[o + 1..], &[]) + o + 2 == e.len()) {
            return self.call_is_inert(&e[..open], &e[open + 1..e.len() - 1], d);
        }
        if !b.iter().all(|&c| is_word(c) || c == b':') {
            return false;
        }
        let last = e.rsplit("::").next().unwrap_or(e);
        if last.bytes().any(|c| c.is_ascii_uppercase()) && !last.bytes().any(|c| c.is_ascii_lowercase()) {
            return true;
        }
        !e.contains("::") && self.binding_is_inert(e, d)
    }

    fn call_is_inert(&self, path: &str, args: &str, depth: u8) -> bool {
        let path = path.split("::<").next().unwrap_or(path);
        let (owner, name) = path.rsplit_once("::").unwrap_or(("", path));
        if self.is_escaping(name) || self.facts.is_inert_type(owner) {
            return true;
        }
        if matches!(name, "Some" | "Ok" | "from" | "new" | "with_capacity" | "default") {
            return split_top(args, b',').iter().all(|a| self.inert(a, depth));
        }
        // `let quoted = |v: &str| format!(..)` in this function.
        if owner.is_empty() {
            if self.is_name_of_escaping_helper(name) {
                return true;
            }
            if let Some((_, closure)) = self.body.split_once(&format!("let {name}=|")) {
                let args_inert = split_top(args, b',').iter().all(|a| self.inert(a, depth));
                let closure = format!("|{}", &closure[..expr_len(closure, b";")]);
                return self.mapper_is_inert(&closure, args_inert, depth);
            }
        }
        if self.call_result_is_inert(owner.is_empty().then_some(self.file).flatten(), name, args, depth) {
            return true;
        }
        // `clamp_limit(limit, 50, 100)` of another crate: nothing the caller wrote goes in, and the
        // name does not say that it reads something.
        self.facts.definitions(self.file, name).1.is_empty()
            && !owner.ends_with(|c: char| c.is_ascii_uppercase())
            && name.starts_with(|c: char| c.is_ascii_lowercase())
            && !owner.rsplit("::").next().is_some_and(|o| o.starts_with(|c: char| c.is_ascii_uppercase()))
            && name.contains('_')
            && !name.split('_').any(|w| {
                matches!(w, "read" | "input" | "get" | "arg" | "args" | "env" | "var" | "recv" | "receive" | "fetch" | "load"
                    | "param" | "params" | "body" | "request" | "header" | "headers" | "query" | "prompt" | "line" | "cookie"
                    | "user" | "raw" | "next" | "ask" | "download" | "path" | "url" | "file" | "stdin" | "payload" | "message")
            })
            && split_top(args, b',').iter().all(|a| self.inert(a, depth))
    }

    fn call_result_is_inert(&self, file: Option<usize>, name: &str, args: &str, depth: u8) -> bool {
        match self.facts.returned_by(self.html.get(), file, name) {
            Returned::Inert => true,
            Returned::AsArguments(needed) => split_top(args, b',')
                .iter()
                .enumerate()
                .all(|(i, a)| (i < 64 && needed & (1 << i) == 0) || self.inert(a, depth)),
            Returned::Unknown => false,
        }
    }

    fn member_is_inert(&self, recv: &str, tail: &str, depth: u8) -> bool {
        let Some(open) = tail.find('(') else {
            return if tail == "await" {
                self.inert(recv, depth)
            } else {
                // A table name fixed when the object was built is not input of this call.
                self.facts.index().inert_fields.contains(tail)
                    || self.declared_type(recv).is_some_and(|t| self.is_inert_field_of(&t, tail))
                    // A field of a value that is fixed in the program, such as one entry of a constant list.
                    || (recv != "self" && recv.bytes().all(is_word) && self.inert(recv, depth))
                    || (recv == "self" && (tail.contains("table") || tail.contains("schema")))
            };
        };
        let args = tail[open + 1..].strip_suffix(')').unwrap_or(&tail[open + 1..]);
        let (name, turbofish) = tail[..open].split_once("::<").unwrap_or((&tail[..open], ""));
        if self.is_escaping(name) || self.facts.is_inert_type(turbofish.trim_end_matches('>')) {
            return true;
        }
        let numeric_arg = args.bytes().next().is_some_and(|c| c.is_ascii_digit());
        match name {
            "len" | "count" | "timestamp" | "timestamp_millis" | "timestamp_micros" | "as_secs" | "as_millis"
            | "to_rfc3339" | "to_rfc3339_opts" | "num_seconds" | "num_minutes" | "num_hours" | "num_days"
            | "as_i64" | "as_u64" | "as_f64" | "as_bool" | "is_empty" | "is_some" | "is_none" | "is_some_and" | "is_none_or"
            | "is_ok" | "is_err" | "contains" | "contains_key" | "starts_with" | "ends_with" | "eq_ignore_ascii_case" | "any"
            | "all" | "exists" | "is_file" | "is_dir" => true,
            // Only number types have these.
            "clamp" | "saturating_add" | "saturating_sub" | "saturating_mul" | "wrapping_add" | "wrapping_sub"
            | "checked_add" | "checked_sub" | "checked_mul" | "div_ceil" => true,
            "filter" if self.keeps_only_words(args) => true,
            "unwrap_or" | "min" | "max" if numeric_arg => true,
            "replace" => (!self.html.get() && doubles_quotes(tail)) || self.inert(recv, depth),
            "unwrap_or" | "or" | "unwrap_or_else" | "or_else" | "chain" | "min" | "max" => {
                self.inert(recv, depth) && self.inert(args.strip_prefix("||").unwrap_or(args), depth)
            }
            "map" | "filter_map" | "find_map" | "flat_map" | "and_then" | "map_or" | "map_or_else" | "then" | "then_some" => {
                let mapped = split_top_closures(args);
                let recv_inert = name.starts_with("then") || self.inert(recv, depth);
                mapped.iter().all(|f| self.mapper_is_inert(f, recv_inert, depth))
            }
            "ok" | "transpose" | "ok_or" | "ok_or_else" | "map_err" | "sort" | "dedup" | "chars" | "lines" | "split" | "to_vec"
            | "to_string" | "to_owned" | "into" | "as_str" | "as_ref" | "as_deref" | "clone" | "cloned" | "copied"
            | "trim" | "to_lowercase" | "to_uppercase" | "to_ascii_lowercase" | "to_ascii_uppercase" | "unwrap"
            | "expect" | "unwrap_or_default" | "iter" | "into_iter" | "collect" | "join" | "concat" | "rev" | "take"
            | "skip" | "filter" | "enumerate" | "first" | "last" | "get" | "as_slice" | "borrow" | "zip" | "repeat"
            | "trim_end_matches" | "trim_start_matches" | "trim_end" | "trim_start" => self.inert(recv, depth),
            _ if recv.starts_with("self") => self.call_result_is_inert(None, name, args, depth),
            // `status.pill_class()`: every method of that name returns fixed text or a number.
            _ => name.contains('_') && self.facts.returned_by(self.html.get(), None, name) == Returned::Inert,
        }
    }

    /// `|id| is_guid(id)`: what passes the filter cannot leave a quoted string.
    fn keeps_only_words(&self, closure: &str) -> bool {
        let Some((param, test)) = closure.strip_prefix('|').and_then(|r| r.split_once('|')) else {
            return !closure.contains('(') && self.facts.accepts_only_words(self.file, closure);
        };
        let param = param.trim_start_matches('&');
        test.split_once('(').is_some_and(|(name, rest)| {
            name.bytes().all(is_word)
                && expr_len(rest, &[]) + 1 == rest.len()
                && rest[..rest.len() - 1].split(',').next().is_some_and(|a| a.trim_start_matches(['&', '*']) == param)
                && self.facts.accepts_only_words(self.file, name)
        })
    }

    /// The type written for a parameter or a `let` of this name, without borrows.
    fn declared_type(&self, name: &str) -> Option<String> {
        if name.is_empty() || !name.bytes().all(is_word) {
            return None;
        }
        if name == "self" {
            return self.implemented_type();
        }
        self.body.match_indices(&format!("{name}:")).find_map(|(at, m)| {
            let before = &self.body[..at];
            let ty = &self.body[at + m.len()..];
            (before.ends_with(['(', ',']) || before.ends_with("let ") || before.ends_with("let mut "))
                .then(|| &ty[..type_len(ty)])
                .filter(|t| !t.is_empty() && !t.starts_with(':'))
                .map(|t| {
                    let t = t.trim_start_matches('&');
                    let t = t.strip_prefix("mut ").unwrap_or(t);
                    let t = t.split('<').next().unwrap_or(t);
                    t.rsplit("::").next().unwrap_or(t).to_owned()
                })
        }).or_else(|| self.type_from_call(name))
    }

    /// `Tone` for `let tone = tone_of(..);` when every function of that name returns a `Tone`.
    fn type_from_call(&self, name: &str) -> Option<String> {
        let start = format!("let {name}=");
        let mut lets = self.body.match_indices(&start);
        let (Some((at, _)), None) = (lets.next(), lets.next()) else { return None };
        let value = &self.body[at + start.len()..];
        let value = &value[..expr_len(value, b";")];
        let open = value.find('(').filter(|&o| o + 2 + expr_len(&value[o + 1..], &[]) == value.len())?;
        let called = &value[..open];
        if !called.bytes().all(is_word) {
            return None;
        }
        let mut types = self.facts.definitions(self.file, called).1.into_iter().map(|(f, at)| {
            let body = FnText::at_offset(self.facts, self.facts.files[f], at).body;
            let header = &body[..body.find('{').unwrap_or(body.len())];
            header.rsplit_once("->").map(|(_, ty)| ty.trim_start_matches('&').to_owned())
        });
        let first = types.next()??;
        (first.bytes().all(is_word) && types.all(|t| t.as_deref() == Some(first.as_str()))).then_some(first)
    }

    /// `Row` for a method in `impl Row { .. }` or `impl Display for Row { .. }`.
    fn implemented_type(&self) -> Option<String> {
        let src = self.facts.files.get(self.file?)?;
        let (at, _) = src[..self.from].rmatch_indices("impl").find(|(i, _)| *i == 0 || src.as_bytes()[i - 1] == b'\n')?;
        let open = at + src[at..].find('{')?;
        if open > self.from || open + 1 + expr_len(&src[open + 1..], &[]) < self.from {
            return None;
        }
        let mut header = compact_rust(&src[at + "impl".len()..open]);
        if let Some(generics) = header.strip_prefix('<') {
            let end = expr_len_of_generics(generics);
            header = generics.get(end..)?.trim_start().to_owned();
        }
        let header = header.split(" where ").next().unwrap_or("");
        // `impl From<Row>for Text`: the space before `for` is gone after a bracket.
        let ty = header.rmatch_indices("for ").find(|(i, _)| *i > 0 && !is_word(header.as_bytes()[i - 1]) || header[..*i].ends_with(' '));
        let ty = ty.map_or(header, |(i, _)| &header[i + "for ".len()..]).split('<').next()?;
        Some(ty.rsplit("::").next().unwrap_or(ty).trim().to_owned()).filter(|t| !t.is_empty())
    }

    fn is_inert_field_of(&self, ty: &str, field: &str) -> bool {
        self.facts.index().typed_fields.get(&format!("{ty}.{field}")) == Some(&true)
    }

    fn mapper_is_inert(&self, f: &str, recv_inert: bool, depth: u8) -> bool {
        let f = f.strip_prefix("move ").unwrap_or(f);
        let Some((params, body)) = f.strip_prefix('|').and_then(|r| r.split_once('|')) else {
            // `.map(quote_literal)`, `.map(String::as_str)` or the default of `map_or`.
            let name = f.rsplit("::").next().unwrap_or(f);
            return self.is_escaping(name)
                || matches!(f, "String::new" | "Vec::new" | "String::default" | "Vec::default" | "Default::default")
                || self.is_name_of_escaping_helper(f)
                || recv_inert && f.contains("::")
                || (!f.contains("::") && self.facts.returned_by(self.html.get(), self.file, name) == Returned::Inert)
                || self.inert(f, depth);
        };
        let names: Vec<String> = if recv_inert {
            params
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|p| !p.is_empty())
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        // `|v| -> String { .. }`
        let body = body.strip_prefix("->").and_then(|r| r.find('{').map(|i| &r[i..])).unwrap_or(body);
        let depth_before = self.open.borrow().len();
        self.open.borrow_mut().extend(names);
        let inert = self.inert(body, depth);
        self.open.borrow_mut().truncate(depth_before);
        inert
    }

    fn binding_is_inert(&self, name: &str, depth: u8) -> bool {
        if self.raw.borrow().iter().any(|n| n == name) {
            return false;
        }
        // A name being resolved adds nothing new to itself (`s = format!("{s} AND ..")`).
        if self.open.borrow().iter().any(|n| n == name) {
            return true;
        }
        self.open.borrow_mut().push(name.to_owned());
        let raw_before = self.raw.borrow().len();
        let verdict = self.every_definition_is_inert(name, depth);
        self.raw.borrow_mut().truncate(raw_before);
        self.open.borrow_mut().pop();
        verdict
    }

    fn every_definition_is_inert(&self, name: &str, depth: u8) -> bool {
        let body = self.body.as_str();
        let b = body.as_bytes();
        let header_end = body.find('{').unwrap_or(0);
        let shadowed = [format!("let {name}="), format!("let {name}:"), format!("let mut {name}="), format!("let mut {name}:")]
            .iter()
            // A binding in a block that ended before the use hides nothing there.
            .any(|l| match body.get(..self.use_at.get()) {
                Some(before) => before.match_indices(l.as_str()).any(|(i, _)| i + expr_len(&body[i..], &[]) >= before.len()),
                None => body.contains(l.as_str()),
            });
        for all in [format!("{name}.chars().all("), format!("{name}.bytes().all(")] {
            if body.find(&all).is_some_and(|i| allows_only_words(&body[i..])) {
                return true;
            }
        }
        let latest = self.last_let_before_use(name, depth);
        let mut defined = latest.is_some();
        for (at, _) in body.match_indices(name) {
            // What the name meant before `let name = quote(name);` does not matter after it.
            if latest.is_some_and(|l| at <= l) {
                continue;
            }
            let end = at + name.len();
            if (at > 0 && (is_word(b[at - 1]) || b[at - 1] == b'.')) || b.get(end).is_some_and(|&c| is_word(c)) {
                continue;
            }
            let before = &body[..at];
            let after = &body[end..];
            let bound = before.ends_with("let ") || before.ends_with("let mut ");
            // Bindings are lexical: only a change of the same variable in a loop reaches back.
            if at > self.use_at.get() && (bound || !after.starts_with(['=', '+', '.', ','])) {
                continue;
            }
            if after.starts_with(':') && !after.starts_with("::") && (bound || at < header_end) {
                if self.facts.is_inert_type(&after[1..][..type_len(&after[1..])]) {
                    defined = true;
                    continue;
                }
                if !bound {
                    if self.every_caller_passes_inert(name) {
                        defined = true;
                        continue;
                    }
                    if !shadowed {
                        return false;
                    }
                    self.raw.borrow_mut().push(name.to_owned());
                    continue;
                }
            }
            let value = if bound {
                let eq = after.find('=');
                let semi = after.find(';').unwrap_or(after.len());
                match eq.filter(|&i| i < semi) {
                    Some(i) => Some(&after[i + 1..]),
                    None => {
                        defined = true;
                        None
                    }
                }
            } else if ["Some(", "Ok("].iter().any(|p| {
                before.strip_suffix(p).is_some_and(|r| r.ends_with("let "))
            }) && after.starts_with(")=")
            {
                let v = &after[2..];
                let stop = expr_len_before_block(v);
                defined = true;
                if !self.inert(&v[..stop], depth) {
                    return false;
                }
                None
            } else if let Some((ty, v)) = unpacked_with_type(before, after) {
                defined = true;
                if !self.facts.is_inert_type(ty) && !self.inert(v, depth) {
                    return false;
                }
                None
            } else if let Some(v) = unpacked_from(before, after) {
                defined = true;
                if !self.inert(v, depth) {
                    return false;
                }
                None
            } else if let Some((list, is_position)) = looped_over(before, after) {
                defined = true;
                if !is_position && !self.inert(list, depth) {
                    return false;
                }
                None
            } else if let Some(sites) = self.calls_of_closure(before, after) {
                defined = true;
                if !sites.iter().all(|a| self.inert(a, depth)) {
                    return false;
                }
                None
            } else if let Some((recv, is_position)) = closure_receiver(before, after) {
                defined = true;
                let by_type = closure_type(before, after).is_some_and(|ty| self.facts.is_inert_type(ty));
                if !is_position && !by_type && !self.inert(recv, depth) {
                    return false;
                }
                None
            } else if before.ends_with("for ") && after.starts_with(" in") {
                let v = after[3..].trim_start();
                defined = true;
                if !self.inert(&v[..expr_len_before_block(v)], depth) {
                    return false;
                }
                None
            } else if let Some((ty, field)) = destructured_field(before, after, name) {
                // `let Row { id, time: at, .. } = row`: as good as the field it is taken from.
                defined = true;
                if !self.is_number_field(field) && !self.is_inert_field_of(ty, field) {
                    return false;
                }
                None
            } else if let Some(taken) = matched_from(before, after).or_else(|| matched_result(before, after)) {
                defined = true;
                if !self.inert(taken, depth) {
                    return false;
                }
                None
            } else if let Some(added) = after.strip_prefix("+=") {
                Some(added)
            } else if after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>") {
                // `name = value` inside a macro call is a named argument, not an assignment.
                (!before.ends_with([',', '('])).then(|| &after[1..])
            } else if let Some(call) = [".push_str(", ".push(", ".extend(", ".insert_str(", ".insert("]
                .iter()
                .find_map(|m| after.strip_prefix(m))
            {
                Some(call)
            } else if ["write!(", "writeln!(", "write!(&mut ", "writeln!(&mut "].iter().any(|m| before.ends_with(m))
                && after.starts_with(',')
            {
                let call = &after[1..];
                if !self.format_is_inert(&split_top(&call[..expr_len(call, &[])], b','), depth) {
                    return false;
                }
                None
            } else {
                None
            };
            if let Some(v) = value {
                defined = true;
                let v = &v[..expr_len(v, b";")];
                let v = let_else_value(v);
                if !split_top(v, b',').iter().all(|p| self.inert(p, depth)) {
                    return false;
                }
            }
        }
        defined
    }

    /// Calls of this function when it is private: only its module and the modules inside can call it.
    /// A call on any value counts, because the type of the value is not known here.
    fn private_call_sites(&self, name: &str, has_self: bool) -> Option<Vec<(usize, usize)>> {
        let file = self.file?;
        let src = self.facts.files[file];
        let line = &src[src[..self.from].rfind('\n').map_or(0, |i| i + 1)..self.from];
        let module = self.facts.modules.get(file).copied().unwrap_or("");
        let file_name = format!("{}.rs", module.rsplit('/').next().unwrap_or(module));
        if line.contains("pub") || self.is_trait_method() || self.facts.index().included.contains(&file_name) {
            return None;
        }
        let inside = module.strip_suffix("lib").or_else(|| module.strip_suffix("main")).filter(|m| m.ends_with('/'));
        let inside = inside.map_or_else(|| format!("{module}/"), str::to_owned);
        let mut sites = Vec::new();
        for (f, text) in self.facts.files.iter().enumerate() {
            if f != file && (module.is_empty() || !self.facts.modules.get(f).is_some_and(|m| m.starts_with(&inside))) {
                continue;
            }
            for (at, _) in text.match_indices(name) {
                let (before, after) = (&text[..at], &text[at + name.len()..]);
                let line = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
                let called = after.starts_with('(') || after.starts_with("::<");
                if !called || before.bytes().next_back().is_some_and(is_word) || line.ends_with("fn ") || line.contains("//") {
                    continue;
                }
                let of_library = ["fs::", "io::", "ptr::", "mem::"].iter().any(|m| before.ends_with(m));
                if (before.ends_with('.') && !has_self) || of_library {
                    continue;
                }
                sites.push((f, at));
            }
        }
        (sites.len() <= MAX_CALL_SITES).then_some(sites)
    }

    /// The function stands in a trait or in `impl Trait for Type`: others call it through the trait.
    fn is_trait_method(&self) -> bool {
        let Some(src) = self.file.and_then(|f| self.facts.files.get(f)) else { return true };
        let before = &src[..self.from];
        let starts_line = |at: usize| before[..at].trim_end_matches(' ').rsplit('\n').next().is_none_or(|l| l.is_empty() || l.starts_with("pub"));
        let last = |word: &str| before.rmatch_indices(word).map(|(i, _)| i).find(|&i| starts_line(i));
        last("impl").max(last("trait ")).is_some_and(|at| {
            let Some(open) = src[at..].find('{').map(|i| at + i) else { return false };
            let header = &src[at..open];
            (header.contains(" for ") || header.contains("trait "))
                && open < self.from
                && open + 1 + expr_len(&src[open + 1..], &[]) > self.from
        })
    }

    /// Offset of the name in the last `let name = ..;` before the use, when that value is inert by
    /// itself and its block still holds the use.
    fn last_let_before_use(&self, name: &str, depth: u8) -> Option<usize> {
        let used = self.use_at.get();
        if used > self.body.len() {
            return None;
        }
        let before = &self.body[..used];
        let single = [format!("let {name}="), format!("let {name}:")]
            .iter()
            .filter_map(|l| before.rfind(l.as_str()).map(|i| (i, l.len())))
            .max();
        // `let (scope, records) = (quote(scope), ..);`
        let several = before.rfind("let(").filter(|i| single.is_none_or(|(at, _)| at < *i)).and_then(|i| {
            let names = &before[i + 4..];
            let names = &names[..names.find(")=")?];
            names.split(',').any(|n| n == name).then_some((i, 4 + names.len() + 2))
        });
        let (at, m) = several.or(single)?;
        if at + expr_len(&self.body[at..], &[]) < used {
            return None;
        }
        let value = &self.body[at + m..];
        let value = &value[..expr_len(value, b";")];
        let value = if self.body.as_bytes()[at + m - 1] == b':' { value.get(type_len(value) + 1..)? } else { value };
        if value.starts_with('=') || at + m + value.len() > used {
            return None;
        }
        // The value was computed where the name still had its older meaning.
        self.use_at.set(at);
        self.raw.borrow_mut().push(name.to_owned());
        let inert = self.inert(let_else_value(value), depth);
        self.raw.borrow_mut().pop();
        self.use_at.set(used);
        inert.then_some(at + m - 1)
    }

    /// What the function passes for a parameter of `let build = |name: &str, ..| ..;`. `None` when
    /// the text around is no such parameter, or when the closure is also used without a call.
    fn calls_of_closure(&self, before: &str, after: &str) -> Option<Vec<&str>> {
        let bar = before.rfind('|')?;
        let header = &before[bar + 1..];
        let params_end = after.find('|')?;
        if header.contains([';', '{', '=', '(']) || after[..params_end].contains([';', '{', '=']) {
            return None;
        }
        let head = before[..bar].strip_suffix("move ").unwrap_or(&before[..bar]).strip_suffix('=')?;
        let closure = &head[crate::rust_source_judge::word_start(head)..];
        if closure.is_empty() || !head.ends_with(&format!("let {closure}")) {
            return None;
        }
        let position = split_top(header.trim_end_matches(['&', ' ']).trim_end_matches("mut"), b',').len();
        let mut args = Vec::new();
        let from = before.len() + params_end;
        for (i, _) in self.body[from..].match_indices(closure) {
            let at = from + i;
            let rest = &self.body[at + closure.len()..];
            // `Control { sql: sql(&delete) }` has a field of the same name.
            if is_word(self.body.as_bytes()[at - 1]) || rest.starts_with(':') || rest.bytes().next().is_some_and(is_word) {
                continue;
            }
            let call = rest.strip_prefix('(')?;
            args.push(*split_top(&call[..expr_len(call, &[])], b',').get(position)?);
        }
        (!args.is_empty()).then_some(args)
    }

    /// True when all calls of this function in the scan pass a quoted or constant value for `param`.
    fn every_caller_passes_inert(&self, param: &str) -> bool {
        self.at_every_call(param, &|caller, arg| caller.is_inert(arg))
    }

    /// True when calls of this function were found and `holds` accepts what each passes for `param`.
    pub(crate) fn at_every_call(&self, param: &str, holds: &dyn Fn(&FnText<'_>, &str) -> bool) -> bool {
        if self.caller_hops >= MAX_CALLER_HOPS {
            return false;
        }
        let Some((name, rest)) = self.body.split_once("fn ").and_then(|(_, r)| r.split_once('(')) else {
            return false;
        };
        let name = name.split('<').next().unwrap_or(name);
        let params = split_top(&rest[..expr_len(rest, &[])], b',');
        let has_self = params.first().is_some_and(|p| p.ends_with("self") && !p.contains(':'));
        let Some(position) = params.iter().position(|p| {
            p.strip_prefix("mut ").unwrap_or(p).strip_prefix(param).is_some_and(|r| r.starts_with(':'))
        }) else {
            return false;
        };
        let position = position - usize::from(has_self);
        // A plain call in a file that has its own function of this name means that one.
        let means_this = |&(file, at): &(usize, usize)| {
            let plain = !self.facts.files[file][..at].ends_with(['.', ':']);
            !plain || self.file.is_none_or(|f| self.facts.definitions(Some(file), name).1.contains(&(f, self.from)))
        };
        let sites = self.private_call_sites(name, has_self)
            .unwrap_or_else(|| self.facts.callers_of(name).iter().copied().filter(means_this).collect());
        !sites.is_empty()
            && sites.iter().all(|&(file, at)| {
                let src = self.facts.files[file];
                let Some(mut caller) = FnText::enclosing(self.facts, src, at) else {
                    return false;
                };
                caller.caller_hops = self.caller_hops + 1;
                caller.html.set(self.html.get());
                // Generic arguments stand between the name and the `(`.
                let Some(open) = src[at..].find('(') else { return false };
                let args = &src[at + open + 1..];
                let args = compact_rust(&args[..expr_len(args, &[])]);
                split_top(&args, b',').get(position).is_some_and(|a| holds(&caller, a))
            })
    }

    /// The compacted text of every function that a plain call `name(..)` here can mean.
    pub(crate) fn bodies_of(&self, name: &str) -> Vec<String> {
        let (_, all) = self.facts.definitions(self.file, name);
        all.into_iter().take(8).map(|(f, at)| FnText::at_offset(self.facts, self.facts.files[f], at).body).collect()
    }

    /// The compacted text, from `fn` to the closing brace.
    pub(crate) fn body(&self) -> &str {
        &self.body
    }

    /// The body uses a `static mut` that its file declares outside the function.
    pub(crate) fn uses_file_static_mut(&self) -> bool {
        let Some(src) = self.file.and_then(|f| self.facts.files.get(f)) else { return false };
        src.match_indices("static mut ").any(|(at, m)| {
            let rest = &src[at + m.len()..];
            let name = &rest[..rest.bytes().take_while(|b| is_word(*b)).count()];
            !name.is_empty()
                && self.body.match_indices(name).any(|(i, _)| {
                    let b = self.body.as_bytes();
                    (i == 0 || !is_word(b[i - 1])) && !b.get(i + name.len()).is_some_and(|c| is_word(*c))
                })
        })
    }

    pub(crate) fn name(&self) -> &str {
        let rest = self.body.split_once("fn ").map_or("", |(_, r)| r);
        &rest[..rest.find(['(', '<']).unwrap_or(rest.len())]
    }

    /// A struct field of this name is declared with a number type, and none with a text type.
    fn is_number_field(&self, name: &str) -> bool {
        self.facts.index().inert_fields.contains(name)
    }

    /// No struct in the scan declares a field of this name with another type than a number. The
    /// struct of a request body can be outside the scan.
    pub(crate) fn may_be_number_field(&self, name: &str) -> bool {
        !self.facts.index().text_fields.contains(name)
    }
}

/// `code` without white space, quotes and escapes, to compare a printed snippet with the source.
fn without_quoting(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(e) = chars.next().filter(|e| !matches!(e, 'n' | 't' | 'r' | '"') && !e.is_whitespace()) {
                    out.push(e);
                }
            }
            '"' | '#' => {}
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out
}

/// The value of `let (a, b) = VALUE;` when `a` or `b` is the name at `before | name | after`.
fn unpacked_from<'n>(before: &str, after: &'n str) -> Option<&'n str> {
    let bound = &before[before.rfind("let(").map(|i| i + 4).or_else(|| before.rfind("let (").map(|i| i + 5))?..];
    let names = |s: &str| s.bytes().all(|c| is_word(c) || matches!(c, b',' | b' '));
    let (rest, value) = after.split_once(")=")?;
    (names(bound) && names(rest)).then(|| let_else_value(&value[..expr_len(value, b";")]))
}

/// The type and the value for the name at `before | name | after` in `let (a, b): (A, B) = VALUE;`.
fn unpacked_with_type<'n>(before: &str, after: &'n str) -> Option<(&'n str, &'n str)> {
    let bound = &before[before.rfind("let(").map(|i| i + 4).or_else(|| before.rfind("let (").map(|i| i + 5))?..];
    let names = |s: &str| s.bytes().all(|c| is_word(c) || matches!(c, b',' | b' '));
    let (rest, typed) = after.split_once("):(")?;
    let (types, value) = typed.split_once(")=")?;
    let ty = split_types(types).into_iter().nth(bound.matches(',').count())?;
    (names(bound) && names(rest)).then(|| (ty, let_else_value(&value[..expr_len(value, b";")])))
}

/// What `for (i, x) in LIST {` runs over when a name of its pattern is at `before | name | after`.
/// Tells also when the name is only the position given by `enumerate`.
fn looped_over<'n>(before: &str, after: &'n str) -> Option<(&'n str, bool)> {
    let open = before.rfind("for")?;
    let bound = &before[open + 3..];
    let names = |s: &str| s.bytes().all(|c| is_word(c) || matches!(c, b'(' | b')' | b',' | b'&' | b' '));
    if !bound.trim_start().starts_with('(') || !names(bound) || before[..open].bytes().last().is_some_and(is_word) {
        return None;
    }
    let (rest, list) = after.split_once(")in").or_else(|| after.split_once(") in"))?;
    if !names(rest) {
        return None;
    }
    let list = list.trim_start();
    let list = &list[..expr_len_before_block(list)];
    Some((list, !bound.contains(',') && list.ends_with(".enumerate()")))
}

/// The expression whose method takes the closure that binds a name at `before | name`:
/// `window` for `window.map(|(from, to)| ..)`. Tells also when the name is only a position.
fn closure_receiver<'n>(before: &'n str, after: &str) -> Option<(&'n str, bool)> {
    let bar = before.rfind('|')?;
    let inside = &before[bar + 1..];
    let names = |s: &str| s.bytes().all(|c| is_word(c) || matches!(c, b'(' | b')' | b',' | b'&' | b' '));
    // `|(name, count): (String, i64)|`: the written type does not change where the value is from.
    let typed = |s: &str| names(&s.replace([':', '<', '>'], ""));
    if !names(inside) || !after.split('|').next().is_some_and(typed) || !after.contains('|') {
        return None;
    }
    let call = before[..bar].strip_suffix("move ").unwrap_or(&before[..bar]);
    // Back to the bracket that holds the closure, then to the start of the receiver.
    let start = |s: &str, stops: &[u8]| {
        let mut depth = 0i32;
        s.bytes()
            .enumerate()
            .rev()
            .find(|&(_, c)| {
                depth += i32::from(matches!(c, b')' | b']' | b'}')) - i32::from(matches!(c, b'(' | b'[' | b'{'));
                depth < 0 || (depth == 0 && stops.contains(&c))
            })
            .map_or(0, |(i, _)| i + 1)
    };
    let head = call[..start(call, b";")].strip_suffix('(')?;
    let expr = &head[start(head, b";=,")..];
    let (recv, _) = split_last_member(expr)?;
    let is_position = inside.starts_with('(') && !inside.contains(',') && recv.ends_with(".enumerate()");
    Some((recv, is_position))
}

/// `i64` for the second name in `|(name, count): (String, i64)|`, when the type is written.
fn closure_type<'n>(before: &str, after: &'n str) -> Option<&'n str> {
    let (_, inside) = before.rsplit_once('|')?;
    let (names, types) = after.split_once('|')?.0.split_once(':')?;
    if !inside.starts_with('(') {
        return names.is_empty().then_some(types);
    }
    let types = types.strip_prefix('(')?.strip_suffix(')')?;
    // A nested tuple or a generic type with a comma would move the positions.
    let plain = !types.contains(['(', '<']) && !inside[1..].contains('(') && names.matches(')').count() == 1;
    plain.then(|| types.split(',').nth(inside.matches(',').count()))?
}

/// The field that `name` is bound to in `let Type { field, field: name, .. } = value`.
fn destructured_field<'n>(before: &'n str, after: &str, name: &'n str) -> Option<(&'n str, &'n str)> {
    let (head, inside) = before.rsplit_once('{')?;
    let ty = head.rsplit_once("let ")?.1;
    let is_type = ty.starts_with(|c: char| c.is_ascii_uppercase()) && ty.bytes().all(|c| is_word(c) || c == b':');
    let closes = after.find('}').is_some_and(|i| after[i..].starts_with("}=") && !after[..i].contains([';', '{']));
    if !is_type || !closes || inside.contains(['}', ';']) || !after.starts_with([',', '}']) {
        return None;
    }
    let own = inside.rsplit(',').next().unwrap_or("");
    Some((ty.rsplit("::").next().unwrap_or(ty), own.strip_suffix(':').unwrap_or(name)))
}

/// `f(x)` for the name in `match f(x) { Ok(name) => .., Err(e) => .. }`.
fn matched_result<'n>(before: &'n str, after: &str) -> Option<&'n str> {
    let head = ["Ok(", "Some("].iter().find_map(|p| before.strip_suffix(p)).filter(|_| after.starts_with(")=>"))?;
    // Back to the brace that opens the `match`.
    let mut depth = 0_i32;
    let open = head.bytes().enumerate().rev().find(|&(_, c)| {
        depth += i32::from(c == b'}') - i32::from(c == b'{');
        depth < 0
    })?.0;
    let value = &head[head[..open].rfind("match ")? + 6..open];
    (expr_len(value, b"{;") == value.len()).then_some(value)
}

/// `b` for the name in `match (a, b) { (Some(x), Some(name)) => .. }`.
fn matched_from<'n>(before: &'n str, after: &str) -> Option<&'n str> {
    let arm = &before[before.rfind(['{', ';']).map_or(0, |i| i + 1)..];
    let open = before.rfind("match(")?;
    let (list, block) = before[open + 6..].split_at(expr_len(&before[open + 6..], &[]));
    // Still inside the block of that `match`, in a pattern and not in the value of an arm.
    if !block.starts_with("){") || expr_len(&block[2..], &[]) != block.len() - 2 || !after.starts_with(')') {
        return None;
    }
    let pattern = arm.rsplit("=>").next().unwrap_or(arm);
    let pattern = &pattern[pattern.rfind("(Some(").filter(|_| pattern.matches("(Some(").count() == 1).unwrap_or(pattern.rfind(",(").map_or(0, |i| i + 1))..];
    let inside = pattern.strip_prefix('(')?;
    let tail = after.split_once("=>")?.0;
    let simple = |s: &str| s.bytes().all(|c| is_word(c) || matches!(c, b'(' | b')' | b',' | b' ' | b'&'));
    if !simple(inside) || !simple(tail) {
        return None;
    }
    let position = inside.matches(',').count();
    split_top(list, b',').get(position).copied()
}

/// `op` stands in `e` outside of every bracket and literal.
fn splits_at_top(e: &str, op: &str) -> bool {
    let b = e.as_bytes();
    let (mut i, mut depth) = (0usize, 0i32);
    while i < b.len() {
        if let Some(end) = literal_at(e, i) {
            i = end;
            continue;
        }
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ if depth == 0 && i > 0 && b[i..].starts_with(op.as_bytes()) => return true,
            _ => {}
        }
        i += 1;
    }
    false
}

/// The initializer of `let PATTERN = VALUE else { .. }`.
fn let_else_value(v: &str) -> &str {
    v.match_indices("else{")
        .find(|&(i, _)| i > 0 && !v[..i].ends_with('}') && expr_len(v, &[]) >= i && is_closed(&v[..i]))
        .map_or(v, |(i, _)| &v[..i])
}

/// True when every bracket opened in `s` is closed in it.
fn is_closed(s: &str) -> bool {
    let b = s.as_bytes();
    let (mut i, mut depth) = (0usize, 0i32);
    while i < b.len() {
        if let Some(end) = literal_at(s, i) {
            i = end;
            continue;
        }
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    depth == 0
}

/// `.replace('\'', "''")`, the standard way to escape a quoted SQL string.
fn doubles_quotes(compact: &str) -> bool {
    ["'\\'',\"''\"", "\"'\",\"''\"", "'\\'',\"\\\\'\""].iter().any(|k| compact.contains(k))
}

/// Length of the expression in `for x in EXPR {` or `if let Some(x) = EXPR {`.
fn expr_len_before_block(s: &str) -> usize {
    let mut from = 0usize;
    loop {
        let n = from + expr_len(&s[from..], b";{");
        if s.as_bytes().get(n) == Some(&b'{') || n >= s.len() || n == from {
            return s[..n].strip_suffix("else").map_or(n, str::len);
        }
        from = n + 1;
        if s.as_bytes().get(n) == Some(&b';') {
            return n;
        }
    }
}

fn split_top_closures(args: &str) -> Vec<&str> {
    // A closure may hold commas in its parameter list: `|(a, b)| ..` keeps them in brackets.
    split_top(args, b',')
}

/// `recv.member(args)` split at the last top-level dot.
pub(crate) fn split_last_member(e: &str) -> Option<(&str, &str)> {
    let mut at = None;
    let mut from = 0usize;
    loop {
        let n = from + expr_len(&e[from..], b".");
        if e.as_bytes().get(n) != Some(&b'.') {
            break;
        }
        if n > 0 && e.as_bytes().get(n + 1).is_some_and(|&c| is_word(c)) {
            at = Some(n);
        }
        from = n + 1;
    }
    at.map(|n| (e[..n].trim_end_matches('?'), e[n + 1..].trim_end_matches('?')))
}

/// `Ok(v)` of `if bad { return Err(e); } Ok(v)`: a block statement ends without a semicolon.
fn after_block_statements(mut tail: &str) -> &str {
    while ["if ", "if!", "if(", "for ", "for(", "while ", "loop{", "match "].iter().any(|k| tail.starts_with(k)) {
        let mut rest = tail;
        loop {
            let open = expr_len(rest, b"{");
            let Some(block) = rest.get(open + 1..) else {
                return tail;
            };
            rest = block.get(expr_len(block, &[]) + 1..).unwrap_or("");
            match rest.strip_prefix("else") {
                Some(next) => rest = next,
                None => break,
            }
        }
        if rest.is_empty() || rest.starts_with(['.', '?', ')', ',']) {
            break;
        }
        tail = rest;
    }
    tail
}

/// Values an `if`/`match`/block expression can produce; `None` when its shape is not understood.
pub(crate) fn branch_values(e: &str) -> Option<Vec<&str>> {
    let mut out = Vec::new();
    if let Some(rest) = e.strip_prefix("match").filter(|r| r.starts_with([' ', '('])) {
        let open = expr_len(rest, b"{");
        let arms = rest.get(open + 1..)?;
        let mut arms = &arms[..expr_len(arms, &[])];
        while let Some(arrow) = arms.find("=>") {
            let value = &arms[arrow + 2..];
            let n = if let Some(block) = value.strip_prefix('{') {
                expr_len(block, &[]) + 2
            } else {
                expr_len(value, b",")
            };
            let arm = &value[..n.min(value.len())];
            // An arm that leaves the function gives the variable no value.
            let leaves = ["return ", "unreachable!(", "panic!(", "todo!(", "unimplemented!("].iter().any(|k| arm.starts_with(k))
                || matches!(arm, "return" | "continue" | "break");
            // `Ok(s) => s` is what the `match` looks at.
            let passes_on = ["Ok(", "Some("].iter().any(|p| arms[..arrow].strip_prefix(p).and_then(|a| a.strip_suffix(')')) == Some(arm));
            if !leaves {
                out.push(if passes_on { rest[..open].trim() } else { arm });
            }
            arms = value.get(n..)?.trim_start_matches(',');
        }
        return Some(out);
    }
    let mut rest = e;
    loop {
        let open = expr_len(rest, b"{");
        let block = rest.get(open + 1..)?;
        let n = expr_len(block, &[]);
        let tail = after_block_statements(split_top(&block[..n], b';').last().copied().unwrap_or(""));
        let exits = ["return", "continue", "break", "unreachable!(", "panic!("].iter().any(|k| tail.starts_with(k));
        if !block[..n].ends_with(';') && !exits {
            out.push(tail);
        }
        match block.get(n + 1..).and_then(|r| r.strip_prefix("else")) {
            Some(next) => rest = next,
            None if block.get(n + 1..).is_some_and(|r| !r.is_empty()) => return None,
            None => return Some(out),
        }
    }
}

#[cfg(test)]
mod tests;
