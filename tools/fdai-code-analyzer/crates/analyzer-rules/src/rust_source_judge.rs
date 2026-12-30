// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Confirms findings of the generic Rust passes against the source of the function they are in.
//!
//! Those passes match names (`from_raw`, `*_KEY`, `duration_since`) and coarse taint, which is
//! enough for a benchmark file with one request and one sink. In application code the same names
//! are mostly harmless, so each rule here asks for the fact that makes the finding true: the path
//! is chosen by the caller, the clock value becomes a token, the literal is a credential. What
//! cannot be read from the source stays reported.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use crate::rust_value_text::{
    compact_rust, expr_len, is_number_type, is_word, literal_at, literal_body, split_last_member, split_top, FnText,
};

/// A finding as the generic passes report it.
pub struct Finding<'a> {
    pub rule: &'a str,
    /// Source snippet of the reported node.
    pub code: &'a str,
    /// Name of the called function or of the variable.
    pub name: &'a str,
    /// The value came in with a request in this function, not only through some parameter.
    pub from_request: bool,
}

/// False when the source of `scope` shows that the finding cannot be true.
#[must_use]
pub fn is_confirmed(finding: &Finding<'_>, scope: Option<&FnText<'_>>) -> bool {
    let code = compact_rust(finding.code);
    let rule = finding.rule.rsplit('/').next().unwrap_or(finding.rule);
    match rule {
        "rust-hardcoded-dsn" => return holds_credential(&code, finding.name),
        "rust-insecure-deser" => return uses_open_format(&code),
        "rust-weak-crypto" => return runs_weak_cipher(&code),
        "rust-tls-no-verify" => {
            let accepts = ["danger_accept_invalid"];
            let rust = analyzer_edb::Language::Rust;
            return !code.contains(accepts[0])
                || (!crate::matched_literal::is_only_literal(finding.code, rust)
                    && crate::matched_literal::acts_on(finding.code, rust, &accepts));
        }
        "rust-unsafe-memory" => return finding.name != "from_raw" || rebuilds_owner(&code),
        _ => {}
    }
    let Some(scope) = scope else {
        // An item outside every function (`static`, `use`) handles no value of a caller.
        return !matches!(rule, "rust-weak-random" | "rust-integer-overflow" | "rust-unchecked-index");
    };
    match rule {
        "rust-path-traversal" => path_arguments(&code)
            .iter()
            .any(|arg| (finding.from_request || scope.caller_chooses_text(arg)) && !scope.is_validated_path(arg)),
        "rust-xss-format" => scope.formats_unescaped_html(&code),
        "rust-command-injection" => finding.from_request || scope.runs_caller_command(&code),
        "rust-ssrf" => last_call_arguments(&code).is_none_or(|args| {
            // `post(&self.http, "POST", &url, body)`: the request goes where the address argument says.
            let addresses: Vec<&str> = args.iter().copied().filter(|a| names_an_address(a)).collect();
            if !addresses.is_empty() && addresses.iter().all(|a| scope.is_own_address(a, &code)) {
                return false;
            }
            args.iter().any(|a| scope.caller_chooses_text(a))
                // The request mark goes by parameter names; visible callers know better.
                || (finding.from_request && !args.iter().any(|a| scope.callers_choose_text_safely(a)))
        }),
        "rust-open-redirect" => scope.redirects_to_caller_host(&code),
        "rust-unrestricted-upload" => scope.stores_caller_file(&code, finding.from_request),
        "rust-integer-overflow" => scope.computes_with_caller_number(&code),
        "rust-unchecked-index" => index_of(&code).is_some_and(|i| scope.is_caller_number(i, 0)),
        "rust-weak-random" => scope.makes_guessable_secret(),
        "rust-toctou-race" => scope.changes_checked_path(&code),
        "rust-mutex-toctou" => scope.decides_across_locks(),
        "rust-unsync-shared-state" => scope.shares_state_without_sync(),
        "rust-csrf-missing-or-weak" => scope.is_http_handler() && !scope.refuses_foreign_writes(&code),
        "rust-info-disclosure" => scope.answers_requests() || prints(scope.body()),
        "rust-sensitive-log-exposure" => !code.contains("format!(") || prints(scope.body()) || scope.answers_requests(),
        _ => true,
    }
}

/// Writes to the log or to the console.
fn prints(code: &str) -> bool {
    ["print!(", "println!(", "dbg!(", "trace!(", "debug!(", "info!(", "warn!(", "error!(", "log!(", "log::", ".log(", "logger",
        "write!(", "writeln!(", "write_all("]
    .iter()
    .any(|k| code.contains(k))
        || code.match_indices(['(', '.']).any(|(open, _)| {
            // `log_info(..)`, `audit.write(..)`: a helper or a value named after the log.
            let from = word_start(&code[..open]);
            let named = words(&code[from..open]);
            if code[open..].starts_with('.') {
                return named.last().is_some_and(|w| matches!(w.as_str(), "log" | "audit"));
            }
            !code[..from].ends_with("fn ") && named.iter().any(|w| matches!(w.as_str(), "log" | "print" | "trace" | "debug"))
        })
}

/// `&target_url`, `endpoint`, `&format!("{hub}/v1")`: the argument that says where a request goes.
fn names_an_address(arg: &str) -> bool {
    let a = arg.trim_start_matches('&');
    if a.starts_with("format!(\"") {
        return true;
    }
    let last = a.rsplit(['.', ':']).next().unwrap_or(a);
    last.bytes().all(is_word) && words(last).iter().any(|w| matches!(w.as_str(), "url" | "uri" | "endpoint" | "host" | "address"))
}

/// `require_mutation_auth`, `validate_same_origin_write_request`, `check_doc_mutation_guards`,
/// `verify_csrf_token`: a check of who sends a write.
fn names_a_write_guard(name: &str) -> bool {
    let w = words(name);
    let checks = w.iter().any(|w| matches!(w.as_str(), "require" | "validate" | "verify" | "check" | "enforce" | "ensure" | "assert" | "authorize"));
    let csrf = w.iter().any(|w| matches!(w.as_str(), "csrf" | "origin"));
    let writes = w.iter().any(|w| matches!(w.as_str(), "mutation" | "mutations" | "write" | "writes"));
    let auth = w.iter().any(|w| matches!(w.as_str(), "auth" | "authz" | "guard" | "guards" | "authorization" | "bearer"));
    checks && (csrf || (writes && auth))
}

/// `verify_operator_control_auth`: a check of who calls, whatever the call does.
fn names_an_auth_check(name: &str) -> bool {
    let w = words(name);
    w.iter().any(|w| matches!(w.as_str(), "require" | "validate" | "verify" | "check" | "enforce" | "ensure" | "authorize"))
        && w.iter().any(|w| matches!(w.as_str(), "auth" | "authz" | "authorization" | "bearer" | "token"))
}

/// The token comes from the `Authorization` header, which a browser never adds to a foreign page's request.
fn reads_the_bearer_token(body: &str) -> bool {
    let low = body.to_ascii_lowercase();
    low.contains("authorization") && low.contains("bearer ") && low.contains("err(") && !low.contains("cookie")
}

/// A guard that finds the session by the cookie alone: a browser sends it with a foreign page's write too.
fn trusts_the_cookie(body: &str) -> bool {
    let low = body.to_ascii_lowercase();
    let calls_a_guard = || {
        body.match_indices('(').any(|(open, _)| {
            let from = word_start(&body[..open]);
            !body[..from].ends_with("fn ") && names_a_write_guard(&body[from..open])
        })
    };
    low.contains("cookie") && !["origin", "sec-fetch", "csrf", "authorization", "bearer", "samesite"].iter().any(|k| low.contains(k)) && !calls_a_guard()
}

/// Where the name at the end of `text` begins.
pub(crate) fn word_start(text: &str) -> usize {
    text.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_').len()
}

fn words(name: &str) -> Vec<String> {
    name.to_ascii_lowercase().split('_').filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// `reset_token`, `api_key`, `nonce`: a name whose value has to be unguessable.
fn names_a_secret(name: &str) -> bool {
    let w = words(name);
    let last = w.last().map_or("", String::as_str);
    let before = w.len().checked_sub(2).map_or("", |i| w[i].as_str());
    matches!(last, "token" | "secret" | "nonce" | "password" | "passwd" | "otp" | "salt" | "csrf" | "apikey")
        || (last == "key" && matches!(before, "api" | "secret" | "access" | "signing" | "encryption" | "private"))
        || (last == "id" && before == "session")
        || (last == "code" && matches!(before, "reset" | "verification" | "invite" | "auth" | "recovery"))
}

/// Clock or a generator that can be replayed, as written in the source.
fn holds_guessable_source(code: &str) -> bool {
    [
        "SystemTime::now", "UNIX_EPOCH", "Utc::now", "Local::now", "Instant::now", "rand::random", "seed_from_u64",
        "xorshift", "SmallRng", ".fetch_add(", "timestamp", "now_ms", "now_nanos", "epoch_ms", "epoch_secs",
    ]
    .iter()
    .any(|k| code.contains(k))
}

/// A secret or an OS generator takes part, so the clock alone does not decide the value.
fn holds_unguessable_source(code: &str) -> bool {
    let low = code.to_ascii_lowercase();
    ["osrng", "getrandom", "systemrandom", "new_v4", "thread_rng", "rand::rng", "/dev/urandom", "fill_bytes", "hmac",
        "sign(", "sign_", "encode(&header", "encoding_key", "encrypt"]
    .iter()
    .any(|k| low.contains(k))
}

/// Text that a person would have to keep secret, as opposed to the name under which one is stored.
fn is_credential_text(value: &str) -> bool {
    let v = value.trim();
    let low = v.to_ascii_lowercase();
    if v.len() < 6
        || v.contains([' ', '^', '$', '{', '<', '*', '\\'])
        || ["redacted", "placeholder", "example", "changeme-in", "your-", "xxxx", "not-a-secret", "not_a_secret"].iter().any(|k| low.contains(k))
    {
        return false;
    }
    // `settings:integrations:slack:v1`, `detection.resource`, `a/b/c`: segments of plain words.
    let segments: Vec<&str> = v.split([':', '/', '.', '#']).filter(|s| !s.is_empty()).collect();
    let is_plain = |s: &str| {
        s.split(['-', '_']).all(|w| {
            let letters = w.bytes().filter(u8::is_ascii_lowercase).count();
            letters + 2 >= w.len() && w.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
    };
    if segments.len() > 1 && segments.iter().all(|s| is_plain(s)) {
        return false;
    }
    // `ephemeral-local-canary-key`: two of its words say that it is made up.
    let made_up = |w: &str| matches!(w, "synthetic" | "ephemeral" | "canary" | "dummy" | "fake" | "fixture");
    if low.split(['-', '_']).filter(|w| made_up(w)).count() >= 2 && is_plain(v) {
        return false;
    }
    // `FDAI_DB_PASSWORD` and `x-api-key` name a variable and a header.
    let env_name = v.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_') && v.contains('_');
    !env_name && !low.starts_with("x-")
}

/// Starts like a token some provider issues, or is a long mix of character classes.
fn looks_generated(value: &str) -> bool {
    let prefixed = ["sk_", "sk-", "pk_", "ghp_", "gho_", "github_pat_", "xox", "AKIA", "AIza", "eyJ", "glpat-", "SG."]
        .iter()
        .any(|p| value.starts_with(p));
    let class = |f: fn(&u8) -> bool| value.bytes().filter(f).count();
    let (digits, upper) = (class(u8::is_ascii_digit), class(u8::is_ascii_uppercase));
    let lower = class(u8::is_ascii_lowercase);
    let opaque = value.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=' | b'_' | b'-'));
    prefixed || (opaque && value.len() >= 20 && digits >= 4 && (upper >= 4 || digits * 4 >= value.len()) && lower + upper >= 4)
}

fn string_literals(code: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < code.len() {
        if let Some(end) = code.is_char_boundary(i).then(|| literal_at(code, i)).flatten() {
            let end = end.min(code.len());
            if code[i..end].contains('"') {
                out.push(literal_body(&code[i..end]));
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// A connection string with a password in it that is not a stand-in.
fn holds_dsn_password(value: &str) -> bool {
    let Some((_, rest)) = value.split_once("://") else {
        return false;
    };
    let Some((user, _)) = rest.split_once('@') else {
        return false;
    };
    let password = user.split_once(':').map_or("", |(_, p)| p);
    let low = password.to_ascii_lowercase();
    !password.is_empty()
        && !password.contains(['{', '$', '<', '*', '['])
        && !matches!(low.as_str(), "password" | "pass" | "pwd" | "pw" | "p" | "secret" | "redacted" | "xxx")
}

fn holds_credential(code: &str, name: &str) -> bool {
    let literals = string_literals(code);
    if literals.iter().any(|v| holds_dsn_password(v)) {
        return true;
    }
    if literals.iter().any(|v| {
        let token = v.split_once("earer ").map_or("", |(_, t)| t);
        token.starts_with("eyJ") && token.split_whitespace().next().is_some_and(|t| t.matches('.').count() == 2 && t.len() > 60)
    }) {
        return true;
    }
    if literals.is_empty() {
        // `const AES_KEY: [u8; 16] = [0x2b, ..]`: a key written as bytes.
        let bytes = code.rsplit_once("=[").map_or("", |(_, b)| b);
        return bytes.matches(',').count() >= 7;
    }
    let field = ["password:\"", "api_key:\"", "secret:\""].iter().find_map(|k| {
        let at = code.find(k)?;
        literals.iter().copied().find(|l| code[at + k.len()..].starts_with(l))
    });
    if let Some(value) = field {
        return is_credential_text(value);
    }
    // A list of names or phrases is a table, not one credential.
    if literals.len() > 1 {
        return literals.iter().any(|v| looks_generated(v));
    }
    let value = literals[0];
    if code.contains("b\"") && !value.is_empty() {
        return is_credential_text(value);
    }
    if !is_credential_text(value) {
        return false;
    }
    let w = words(name);
    // `LICENSE_SECRET_NAME`, `CLIENT_SECRET_FIELD`: the constant says what the text is.
    let describes = w.last().is_some_and(|l| {
        matches!(l.as_str(), "name" | "env" | "field" | "header" | "path" | "prefix" | "suffix" | "label" | "id" | "column"
            | "param" | "url" | "uri" | "scope" | "kind" | "type" | "pattern" | "file" | "mount" | "ref" | "marker"
            | "purpose" | "context" | "domain" | "schema" | "reason" | "error" | "message" | "status" | "policy")
    });
    // `STAGED_LICENSE_SECRET = "app-staged-license"` names the stored secret after its content.
    let plain = value.bytes().all(|c| c.is_ascii_lowercase() || c == b'-');
    let of: Vec<&String> = w.iter().take(w.len().saturating_sub(1)).collect();
    let segments: Vec<&str> = value.split('-').collect();
    if plain
        && w.last().is_some_and(|l| l == "secret")
        && of.len() >= 2
        && of.iter().all(|n| segments.contains(&n.as_str()))
        && !segments.iter().any(|v| matches!(*v, "secret" | "key" | "password" | "token" | "pass"))
    {
        return false;
    }
    // `DATABASE_SECRET = "hub-database-url"`: the words of the constant and what is stored there.
    let named_after = !of.is_empty() && of.iter().all(|n| segments.contains(&n.as_str()));
    if plain
        && named_after
        && w.last().is_some_and(|l| l == "secret")
        && segments.len() >= 3
        && segments.last().is_some_and(|l| matches!(*l, "url" | "key" | "token" | "password" | "secret"))
    {
        return false;
    }
    let compared: String = value.bytes().filter(u8::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase() as char).collect();
    looks_generated(value) || (names_a_secret(name) && !describes && compared != w.concat())
}

/// Formats whose reader can be steered into building types or huge structures the caller did not
/// ask for. `serde_json` into a declared type is not one of them.
fn uses_open_format(code: &str) -> bool {
    let low = code.to_ascii_lowercase();
    ["bincode", "rmp", "pickle", "yaml", "cbor", "ciborium", "postcard", "ron::", "msgpack", "deserialize", "permissive"]
        .iter()
        .any(|k| low.contains(k))
}

/// `Box::from_raw(p)` and its kin take ownership of a pointer; other `from_raw` are constructors.
fn rebuilds_owner(code: &str) -> bool {
    ["Box", "Arc", "Rc", "Weak", "CString", "Waker", "RawWaker", "NonNull", "Vec", "String", "CStr", "Handle"].iter().any(|t| {
        code.match_indices("::from_raw").any(|(at, _)| {
            let owner = code[..at].strip_suffix('>').map_or(&code[..at], |g| g.rsplit_once("::<").map_or(g, |(o, _)| o));
            owner.ends_with(t) && !owner.as_bytes()[..owner.len() - t.len()].last().is_some_and(|&c| is_word(c))
        })
    })
}

const PATH_CALLS: [&str; 19] = [
    "fs::read_to_string(", "fs::read(", "fs::read_dir(", "fs::write(", "fs::metadata(", "fs::symlink_metadata(",
    "fs::create_dir_all(", "fs::create_dir(", "fs::copy(", "fs::rename(", "fs::remove_file(", "fs::remove_dir_all(",
    "File::open(", "File::create(", "fs::remove_dir(", "File::create_new(", "fs::set_permissions(", "fs::hard_link(",
    "fs::canonicalize(",
];

/// Paths given to a file operation. None for a node that only post-processes its result.
fn path_arguments(code: &str) -> Vec<&str> {
    let mut args = path_call_arguments(code).unwrap_or_default();
    let both = ["copy(", "rename(", "hard_link("].iter().any(|c| code.contains(c));
    args.truncate(if both { 2 } else { 1 });
    args
}

fn path_call_arguments(code: &str) -> Option<Vec<&str>> {
    let (at, len) = PATH_CALLS.iter().filter_map(|c| Some((code.find(c)?, c.len()))).min().or_else(|| {
        let at = code.contains("OpenOptions").then(|| code.rfind(".open("))??;
        Some((at, ".open(".len()))
    })?;
    let args = &code[at + len..];
    let n = expr_len(args, &[]);
    let after = args.get(n + 1..).unwrap_or("").trim_start_matches('?');
    (after.is_empty() || after == ".await").then(|| split_top(&args[..n], b','))
}

/// Arguments of the call that `code` ends in, after `?` and `.await`.
fn last_call_arguments(code: &str) -> Option<Vec<&str>> {
    let call = code.trim_end_matches([';', '?']);
    let call = call.strip_suffix(".await").unwrap_or(call).strip_suffix(')')?;
    let open = call.match_indices('(').map(|(i, _)| i).find(|&i| i + 1 + expr_len(&call[i + 1..], &[]) == call.len())?;
    Some(split_top(&call[open + 1..], b','))
}

/// A broken algorithm is called or keyed here. `kerberos_rc4_count` and a `crc32` header field only
/// name one.
fn runs_weak_cipher(code: &str) -> bool {
    let low = code.to_ascii_lowercase();
    let names = ["rc4", "crc32"];
    if !names.iter().any(|k| low.contains(k)) {
        return true;
    }
    let calls = ["rc4(", "rc4::", "rc4_encrypt(", "rc4_decrypt(", "rc4_crypt(", "rc4_apply(", "rc4_keystream(", "crc32(", "crc32::"];
    calls.iter().any(|k| {
        low.match_indices(k).any(|(at, _)| at == 0 || !is_word(low.as_bytes()[at - 1])) && !low.contains(&format!("fn {k}"))
    }) || ["des_encrypt", "aes_ecb", "md5", "sha1"].iter().any(|k| low.contains(k))
}

/// `i` of `data[i]`.
fn index_of(code: &str) -> Option<&str> {
    let body = code.trim_end_matches(';').strip_suffix(']')?;
    let open = body.match_indices('[').map(|(i, _)| i).find(|&i| i + 1 + expr_len(&body[i + 1..], &[]) == body.len())?;
    Some(&body[open + 1..])
}

/// The caller controls the content of a parameter of this type.
fn is_text_type(ty: &str) -> bool {
    let t = ty.trim_start_matches('&').trim_start_matches("'_ ").trim_start_matches("mut ");
    let t = t.strip_prefix("Option<").map_or(t, |r| r.trim_end_matches('>')).trim_start_matches('&');
    let t = if t.starts_with('\'') { t.split_once(' ').map_or(t, |(_, r)| r) } else { t };
    matches!(t, "str" | "String" | "std::string::String" | "Cow<str>") || t.starts_with("Cow<'") || is_request_type(t)
}

/// Types web frameworks fill from a request.
fn is_request_type(ty: &str) -> bool {
    let t = ty.trim_start_matches('&').trim_start_matches("mut ");
    let last = t.split('<').next().unwrap_or(t);
    let last = last.rsplit("::").next().unwrap_or(last);
    // `Path<String>` is an extractor, `Path` is a file path.
    matches!(last, "Query" | "Json" | "Form" | "Multipart" | "HeaderMap" | "HttpRequest" | "Request" | "RawQuery" | "Bytes")
        || (last == "Path" && t.contains('<'))
}

impl FnText<'_> {
    /// `name: type` of the parameters; patterns such as `Path(id): Path<String>` keep all names.
    fn parameters(&self) -> Vec<(String, String)> {
        let body = self.body();
        let Some(rest) = body.split_once("fn ").and_then(|(_, r)| {
            // Skip generics, which may hold `Fn(..)`.
            let open = r.find('(')?;
            let from = match r[..open].find('<') {
                Some(_) => r.find(">(").map_or(open, |i| i + 1),
                None => open,
            };
            Some(&r[from + 1..])
        }) else {
            return Vec::new();
        };
        split_top(&rest[..expr_len(rest, &[])], b',')
            .into_iter()
            .filter_map(|p| {
                let (name, ty) = p.split_once(':').filter(|(_, t)| !t.starts_with(':'))?;
                Some((name.to_owned(), ty.to_owned()))
            })
            .collect()
    }

    fn parameter_type(&self, name: &str) -> Option<String> {
        self.parameters().into_iter().find_map(|(pattern, ty)| identifiers(&pattern).contains(&name.to_owned()).then_some(ty))
    }

    /// Every value given to `name` in this function.
    fn values_of(&self, name: &str) -> Vec<String> {
        let body = self.body();
        let b = body.as_bytes();
        let mut out = Vec::new();
        for (at, _) in body.match_indices(name) {
            let end = at + name.len();
            if (at > 0 && (is_word(b[at - 1]) || b[at - 1] == b'.')) || b.get(end).is_some_and(|&c| is_word(c)) {
                continue;
            }
            let before = &body[..at];
            let after = &body[end..];
            // The `let` or `for` this name belongs to, with patterns such as `Some((name,_))`.
            let start = before.rfind(['=', ';', '{', '}']).map_or(0, |i| i + 1);
            let head = &before[start..];
            // `let (name, _) = ..` has no space after compaction.
            let in_let = ["let ", "let("].iter().find_map(|l| head.strip_prefix(l).or_else(|| head.split_once(l).map(|(_, r)| r)));
            if let Some(pattern) = in_let {
                if !pattern.contains(':') || pattern.contains("::") {
                    let eq = after.find('=').filter(|&i| !after[..i].contains([';', '{']));
                    if let Some(eq) = eq {
                        let v = &after[eq + 1..];
                        out.push(v[..expr_len(v, b";")].to_owned());
                    }
                }
            } else if let Some(rest) = after.strip_prefix(" in ").filter(|_| before.ends_with("for ")) {
                out.push(rest[..expr_len(rest, b"{")].to_owned());
            } else if after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>") && !before.ends_with([',', '(']) {
                out.push(after[1..1 + expr_len(&after[1..], b";")].to_owned());
            }
        }
        out
    }

    /// True when `expr` is built, possibly over several bindings, from something `is_origin` accepts:
    /// it is asked about the type of each parameter found on the way.
    fn reaches_parameter(&self, expr: &str, is_origin: &dyn Fn(&str) -> bool, origins: &mut Vec<String>) {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut open = identifiers(expr);
        while let Some(name) = open.pop() {
            if seen.len() > 64 || !seen.insert(name.clone()) {
                continue;
            }
            let values = self.values_of(&name);
            if values.is_empty() {
                if self.parameter_type(&name).is_some_and(|t| is_origin(&t)) {
                    origins.push(name);
                }
                continue;
            }
            if self.parameter_type(&name).is_some_and(|t| is_origin(&t)) {
                origins.push(name);
            }
            open.extend(values.iter().flat_map(|v| identifiers(v)));
        }
    }

    /// `expr` comes from text parameters, and every call of this function in the scan passes text
    /// that no outside party picked.
    fn callers_choose_text_safely(&self, expr: &str) -> bool {
        let mut origins = Vec::new();
        self.reaches_parameter(expr, &is_text_type, &mut origins);
        !origins.is_empty() && origins.iter().all(|name| self.at_every_call(name, &|caller, arg| !caller.caller_chooses_text(arg)))
    }

    /// True when text the caller supplies ends up in `expr`. When every call of this function is in
    /// the scan, the callers decide.
    fn caller_chooses_text(&self, expr: &str) -> bool {
        let mut origins = Vec::new();
        self.reaches_parameter(expr, &is_text_type, &mut origins);
        origins.iter().any(|name| {
            self.parameter_type(name).is_some_and(|t| is_request_type(&t))
                || !self.at_every_call(name, &|caller, arg| !caller.caller_chooses_text(arg))
        })
    }

    /// The caller picks the program, a part of a shell script, or a whole argument.
    fn runs_caller_command(&self, code: &str) -> bool {
        let Some((_, rest)) = code.split_once("Command::new(") else {
            return true;
        };
        let program = &rest[..expr_len(rest, &[])];
        if literal_at(program, 0) != Some(program.len()) {
            return self.caller_chooses_text(program);
        }
        // Git reads what follows as a revision, never as an option.
        if program == "\"git\"" && rest.contains("\"--end-of-options\",") {
            return false;
        }
        [".arg(", ".args("].iter().any(|m| {
            rest.match_indices(m).any(|(at, _)| {
                let args = &rest[at + m.len()..];
                self.caller_chooses_text(&args[..expr_len(args, &[])])
            })
        })
    }

    /// The caller picks both where the file goes and what is in it.
    fn stores_caller_file(&self, code: &str, from_request: bool) -> bool {
        let Some(args) = path_call_arguments(code) else {
            // The node after the write, such as `.map_err(..)`, is the same finding again.
            return !PATH_CALLS.iter().any(|c| code.contains(c));
        };
        let path = args.first().copied().unwrap_or("");
        let content = args.get(1).copied().unwrap_or("");
        let mut origins = Vec::new();
        self.reaches_parameter(content, &|t| is_text_type(t) || t.contains("[u8]") || t.contains("Vec<u8>") || t.contains("Bytes"), &mut origins);
        (from_request || self.caller_chooses_text(path)) && (from_request || !origins.is_empty())
    }

    /// The target of a redirect does not start with a path of this site or a fixed host.
    fn redirects_to_caller_host(&self, code: &str) -> bool {
        let Some(at) = code.find("Redirect::") else {
            return true;
        };
        let Some(open) = code[at..].find('(') else {
            return true;
        };
        let target = &code[at + open + 1..];
        !self.starts_with_fixed_host(&target[..expr_len(target, &[])], 0)
    }

    fn starts_with_fixed_host(&self, expr: &str, depth: u8) -> bool {
        if depth > 6 {
            return false;
        }
        let e = expr.trim_start_matches('&');
        let text = e.strip_prefix("format!(").or_else(|| e.strip_prefix("String::from(")).unwrap_or(e);
        if let Some(end) = literal_at(text, 0) {
            let t = literal_body(&text[..end]);
            let host = t.split_once("://").map(|(_, r)| r);
            return match host {
                Some(h) => h.find(['/', '{']).is_some_and(|i| i > 0 && h[i..].starts_with('/')) || !h.contains('{'),
                None => t.starts_with('/') && !t.starts_with("//") && !t.starts_with("/{"),
            };
        }
        if let Some(arms) = crate::rust_value_text::branch_values(e) {
            return !arms.is_empty() && arms.iter().all(|a| self.starts_with_fixed_host(a, depth + 1));
        }
        if e.is_empty() || !e.bytes().all(is_word) {
            return false;
        }
        let values = self.values_of(e);
        if values.is_empty() {
            return self.at_every_call(e, &|caller, arg| caller.starts_with_fixed_host(arg, depth + 1));
        }
        values.iter().all(|v| self.starts_with_fixed_host(v, depth + 1))
    }

    /// An integer that arrives as a parameter or is parsed from request text.
    fn is_caller_number(&self, expr: &str, depth: u8) -> bool {
        if depth > 8 {
            return false;
        }
        let mut e = expr.trim().trim_start_matches(['&', '*', '-', '(']).trim_end_matches('?');
        if let Some((value, _)) = e.rsplit_once(" as ") {
            e = value;
        }
        if e.bytes().all(is_word) && !e.is_empty() {
            let values = self.values_of(e);
            return if values.is_empty() {
                self.parameter_type(e).is_some_and(|t| is_number_type(&t))
            } else {
                values.iter().any(|v| self.is_caller_number(v, depth + 1))
            };
        }
        let mut origins = Vec::new();
        if e.contains(".parse") {
            self.reaches_parameter(e, &is_text_type, &mut origins);
            return !origins.is_empty();
        }
        let Some((recv, tail)) = split_last_member(e) else {
            return false;
        };
        match tail.split('(').next().unwrap_or(tail) {
            t if t.len() == tail.len() => {
                // A field of a request body.
                let root: String = recv.chars().take_while(|c| is_word(*c as u8)).collect();
                self.may_be_number_field(tail) && self.parameter_type(&root).is_some_and(|t| is_request_type(&t))
            }
            "unwrap" | "expect" | "unwrap_or" | "unwrap_or_default" | "clone" | "into" | "abs" | "wrapping_add"
            | "wrapping_mul" | "wrapping_sub" => self.is_caller_number(recv, depth + 1),
            _ => false,
        }
    }

    /// `a.wrapping_add(b)`, `a * b`, `a as u16` where the operands are numbers the caller picks.
    fn computes_with_caller_number(&self, code: &str) -> bool {
        for call in [".wrapping_add(", ".wrapping_mul(", ".wrapping_sub(", ".pow("] {
            if let Some((left, right)) = code.split_once(call) {
                // Keep the operand itself of `"add"=>a` and `let x=a`.
                let left = left.rsplit(['=', '>', '(', ',', '{']).next().unwrap_or(left);
                let right = &right[..expr_len(right, &[])];
                return self.is_caller_number(left, 0) && (call == ".pow(" || self.is_caller_number(right, 0));
            }
        }
        if let Some((value, _)) = code.rsplit_once(" as ").filter(|(_, t)| t.bytes().all(is_word)) {
            return self.is_caller_number(value, 0);
        }
        // Items the pass attached to a line with an operator, and `->` of a signature.
        let item = code.trim_start_matches("pub ").trim_start_matches("pub(crate)");
        if ["use ", "static ", "const ", "fn "].iter().any(|k| item.trim_start().starts_with(k)) || code.contains("->") {
            return false;
        }
        for op in ["+=", "-=", "*=", "<<", ">>", "+", "-", "*"] {
            if let Some((left, right)) = code.split_once(op) {
                // The operand next to the operator, without `let sum=` or `f(` before it.
                let left = left.rsplit(['=', '(', ',', '{', ';']).next().unwrap_or(left);
                let right = &right[..expr_len(right, b",;")];
                return [left, right].iter().any(|n| self.is_caller_number(n, 0) && !self.is_bounded_by_arm(n.trim_matches(['(', ')']), code));
            }
        }
        code.strip_prefix('-').is_some_and(|v| self.is_caller_number(v, 0))
    }

    /// The function mints a secret, or binds one, from the clock or a replayable generator.
    fn makes_guessable_secret(&self) -> bool {
        let body = self.body();
        let name = self.name();
        let w = words(name);
        let mints = w.first().is_some_and(|f| {
            matches!(f.as_str(), "generate" | "gen" | "new" | "make" | "create" | "mint" | "issue" | "random")
        });
        let last = w.last().map_or("", String::as_str);
        if name == "generate" || (mints && (names_a_secret(name) || last == "key")) {
            return holds_guessable_source(body) && !holds_unguessable_source(body);
        }
        let from_clock = |mut open: Vec<String>, name: &str| {
            let mut text = String::new();
            let mut seen = BTreeSet::from([name.to_owned()]);
            while let Some(v) = open.pop() {
                for id in identifiers(&v) {
                    if seen.len() < 32 && seen.insert(id.clone()) {
                        open.extend(self.values_of(&id));
                    }
                }
                text.push_str(&v);
                text.push(';');
            }
            // A lookup or a decode that merely happens near the clock is not minting.
            ["SystemTime::now", "UNIX_EPOCH", "Utc::now", "rand::random", "seed_from_u64", "xorshift", "SmallRng"]
                .iter()
                .any(|k| text.contains(k))
                && !holds_unguessable_source(&text)
                && !text.contains(".await")
        };
        // `fn otp() -> u32 { .. }` returns the secret that it is named after.
        if names_a_secret(name) && from_clock(self.returned_values(), name) {
            return true;
        }
        body.match_indices("let ").any(|(at, _)| {
            let rest = body[at + 4..].trim_start_matches("mut ");
            let bound: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            let values = self.values_of(&bound);
            // `let token = line.split_whitespace().next()`: a piece of a text that is being read.
            let is_read = !values.is_empty()
                && values.iter().all(|v| [".split_whitespace()", ".split(", ".split_once(", ".strip_prefix("].iter().any(|k| v.contains(k)));
            // A temporary file that must not exist yet fails on a guessed name.
            let is_new = body.contains(".create_new(true)") || (body.contains("DirBuilder::new()") && !body.contains(".recursive(true)"));
            let names_new_file = bound == "nonce" && is_new && body.contains("temp_dir");
            names_a_secret(&bound) && !is_read && !names_new_file && from_clock(values, &bound)
        })
    }

    /// The last expression of the body and the value of each `return`.
    fn returned_values(&self) -> Vec<String> {
        let body = self.body();
        let mut out: Vec<String> = body
            .match_indices("return ")
            .map(|(at, m)| body[at + m.len()..].to_owned())
            .map(|v| v[..expr_len(&v, b";")].to_owned())
            .collect();
        if let Some(open) = body.find('{') {
            let mut rest = &body[open + 1..];
            while let Some(next) = rest.get(expr_len(rest, b";")..).and_then(|r| r.strip_prefix(';')) {
                rest = next;
            }
            out.push(rest[..expr_len(rest, b";")].to_owned());
        }
        out
    }

    /// The path of this operation was tested before, and acting on it later can hit another file.
    fn changes_checked_path(&self, code: &str) -> bool {
        path_arguments(code).iter().any(|path| self.changes_path_after_check(path.trim_start_matches('&'), code))
    }

    fn changes_path_after_check(&self, path: &str, code: &str) -> bool {
        // Creating a directory that already exists is not an error to exploit.
        if path.is_empty() || code.contains("create_dir") {
            return false;
        }
        let body = self.body();
        let at = body.find(code).unwrap_or(body.len());
        let before = &body[..at];
        // `if path.exists() { remove_file(path); } rename(tmp, path)`: making room for a file that is
        // moved in as a whole. Whatever is there by then is meant to go.
        let after = body.get(at + code.len()..).unwrap_or("");
        if code.contains("remove_file(") && after.find("rename(").is_some_and(|i| after[i..].split(';').next().is_some_and(|c| c.contains(&format!(",{path})")) || c.contains(&format!(",&{path})")))) {
            return false;
        }
        let tested = |t: &str| {
            [format!("{path}{t}"), format!("Path::new({path}){t}"), format!("Path::new(&{path}){t}")].iter().any(|k| before.contains(k))
        };
        // A size or a time read before may be out of date without harm; who owns the file and whether
        // it is a link are what an attacker swaps.
        let looked_up = ["symlink_metadata(", "metadata("].iter().any(|m| {
            before.contains(&format!("{m}{path})")) || before.contains(&format!("{m}&{path})"))
        }) || tested(".symlink_metadata(") || tested(".metadata(");
        // `symlink_metadata` by itself only avoids following a link.
        let trusts = ["is_symlink", ".permissions(", ".mode(", ".uid(", ".gid(", ".readonly("].iter().any(|k| before.contains(k));
        let inspected = looked_up && (trusts || code.contains("remove_") || code.contains("write("));
        let changes = ["fs::write(", "remove_file(", "remove_dir", "rename(", "copy(", "File::create(", "set_permissions("]
            .iter()
            .any(|m| code.contains(m));
        let exists = [".exists()", ".is_file()", ".is_dir()", ".try_exists()"].iter().any(|t| tested(t));
        // Reading after `exists()` only fails; reading after a metadata check can read another file.
        inspected || (exists && changes)
    }

    /// The same mutex is released and taken again, and what was read first decides a later write.
    fn decides_across_locks(&self) -> bool {
        let body = self.body();
        let mut locks: Vec<(&str, usize, bool)> = Vec::new();
        for (at, m) in body.match_indices(".lock()") {
            let from = receiver_start(&body[..at]);
            let receiver = &body[from..at];
            if !["stdout()", "stderr()", "stdin()"].iter().any(|s| receiver.ends_with(s)) {
                locks.push((receiver, at + m.len(), body[..from].ends_with('*')));
            }
        }
        locks.iter().enumerate().any(|(i, &(receiver, first, copied))| {
            locks[i + 1..].iter().filter(|l| l.0 == receiver).any(|&(_, second, _)| {
                let held = &body[first..second];
                let after = &body[second..];
                let after = &after[..after.find(".lock()").unwrap_or(after.len())];
                let reads = [".get(", ".contains", ".len()", ".is_empty()", ".is_some()", ".is_none()", ".clone()"]
                    .iter()
                    .any(|r| held.contains(r))
                    // `let n = *x.lock()..; if n > 0 {`: the copy decides after the lock is gone.
                    || (copied && held.contains("if "))
                    // `let ok = { x.lock()..balance >= n }; if ok {`
                    || (held.contains("if ") && [">=", "<=", "==", "!="].iter().any(|c| held.split("if ").next().is_some_and(|h| h.contains(c))));
                let writes = [".insert(", ".push", ".remove(", ".retain(", ".clear()", "=Some(", "=None", "+=", "-="]
                    .iter()
                    .any(|r| after.contains(r));
                // Returning the cached value and filling the cache otherwise loses nothing when it races.
                reads && writes && !held.contains("return")
            })
        })
    }

    /// `static mut`, or a relaxed flag that is tested and then set in two steps.
    fn shares_state_without_sync(&self) -> bool {
        let body = self.body();
        body.contains("static mut ")
            || self.uses_file_static_mut()
            || body.match_indices(".load(Ordering::Relaxed)").any(|(at, m)| {
                let from = receiver_start(&body[..at]);
                let flag = &body[from..at];
                let head = &body[..from];
                (head.ends_with("if ") || head.ends_with("if!")) && body[at + m.len()..].contains(&format!("{flag}.store("))
            })
    }

    /// The function hands its text to a client.
    fn answers_requests(&self) -> bool {
        self.is_http_handler()
            || ["Json(", "HttpResponse", "Response::", "StatusCode", "into_response", "Resp::", "Html(", "json!("].iter().any(|k| self.body().contains(k))
    }

    /// The sender of the write at `code` is checked first: a guard refuses the request, or the write
    /// runs as the verified caller of a bearer token, which a browser does not attach by itself.
    fn refuses_foreign_writes(&self, code: &str) -> bool {
        let body = self.body();
        let at = body.find(code).unwrap_or(body.len());
        let before = &body[..at];
        let guarded = before.match_indices('(').any(|(open, _)| {
            let from = word_start(&before[..open]);
            let name = &before[from..open];
            let guards = names_a_write_guard(name) || (names_an_auth_check(name) && {
                let bodies = self.bodies_of(name);
                !bodies.is_empty() && bodies.iter().all(|b| reads_the_bearer_token(b))
            });
            if !guards || before[..from].ends_with("fn ") || self.bodies_of(name).iter().any(|b| trusts_the_cookie(b)) {
                return false;
            }
            // The answer is used: `if let Err(..) = guard(..)`, `match guard(..)`, `guard(..)?`.
            let head = &before[before[..from].rfind([';', '{', '}']).map_or(0, |i| i + 1)..from];
            let args = &before[open + 1..];
            let rest = args.get(expr_len(args, &[]) + 1..).unwrap_or("");
            let rest = rest.strip_prefix(".await").unwrap_or(rest);
            head.contains("if let Err") || head.contains("if let Some") || head.contains("match ") || head.contains("Ok(") || rest.starts_with('?')
                || (head.contains("if ") && rest.starts_with('{'))
        });
        let as_caller = code.contains("identity.principal") && !before.contains("let identity=Identity");
        // `let auth = extract_auth(headers)` passed on: the service behind decides with the caller's token.
        let forwards = code.contains("_with_headers(") && self.values_of("auth").iter().any(|v| v.contains("auth") && v.contains("headers"));
        guarded || as_caller || forwards
    }

    /// The path went through a check that can refuse it: `let clean = validate_rel_path(rel)?`.
    fn is_validated_path(&self, expr: &str) -> bool {
        let mut open = identifiers(expr);
        let mut seen = BTreeSet::new();
        while let Some(name) = open.pop() {
            if seen.len() > 16 || !seen.insert(name.clone()) {
                continue;
            }
            for v in self.values_of(&name) {
                let checked = v.split_once('(').is_some_and(|(f, _)| {
                    let w = words(f.rsplit("::").next().unwrap_or(f));
                    w.first().is_some_and(|w| matches!(w.as_str(), "validate" | "validated" | "check" | "checked" | "ensure"))
                        && w.iter().any(|w| matches!(w.as_str(), "path" | "rel" | "relative" | "filename"))
                });
                if checked && v.ends_with('?') {
                    return true;
                }
                open.extend(identifiers(&v));
            }
        }
        false
    }

    /// The address comes from the settings of this service, or an authority check accepted it.
    fn is_own_address(&self, expr: &str, code: &str) -> bool {
        let body = self.body();
        let before = &body[..body.find(code).unwrap_or(body.len())];
        let name = expr.trim_start_matches('&');
        if name.bytes().all(is_word) {
            let checked = before.match_indices(&format!("(&{name},")).chain(before.match_indices(&format!("(&{name})"))).any(|(i, _)| {
                let from = word_start(&before[..i]);
                let w = words(&before[from..i]);
                w.first().is_some_and(|w| matches!(w.as_str(), "validate" | "verify" | "check" | "ensure"))
                    && w.iter().any(|w| matches!(w.as_str(), "authority" | "host" | "allowlist" | "allowed" | "ssrf" | "egress"))
            });
            if checked {
                return true;
            }
        }
        let mut origins = Vec::new();
        self.reaches_parameter(expr, &|_| true, &mut origins);
        let owned = |t: &str| ["State", "Config", "Settings", "Options"].iter().any(|k| t.contains(k)) && !is_request_type(t);
        let mut text = expr.to_owned();
        let mut open = identifiers(expr);
        let mut seen = BTreeSet::new();
        while let Some(name) = open.pop() {
            if seen.len() < 32 && seen.insert(name.clone()) {
                for v in self.values_of(&name) {
                    open.extend(identifiers(&v));
                    text.push_str(&v);
                }
            }
        }
        // A setting has to be seen on the way; an address of unknown origin stays reported.
        let configured = ["self.config.", "self.settings.", ".config.", "connection.endpoint", "settings."].iter().any(|k| text.contains(k));
        configured && origins.iter().all(|n| self.parameter_type(n).is_some_and(|t| owned(&t)))
    }

    /// `now - ts` where `ts` was parsed from a request in this function and nothing tested it before:
    /// the smallest and the largest number overflow the operation.
    #[must_use]
    pub fn overflows_on_request_number(&self, code: &str) -> bool {
        let code = compact_rust(code);
        let body = self.body();
        let Some(at) = body.find(&code) else {
            return false;
        };
        let operator = [" - ", "-", "+", "*"].iter().find_map(|op| code.split_once(op));
        let Some((left, right)) = operator.filter(|(l, r)| [l, r].iter().all(|x| !x.is_empty() && x.bytes().all(is_word))) else {
            return false;
        };
        [left, right].iter().any(|name| {
            let parsed = self.values_of(name).iter().any(|v| {
                let mut origins = Vec::new();
                let wide = !["f64", "f32", "u8", "u16", "i8", "i16", "u32", "i32"].iter().any(|t| v.contains(&format!("::<{t}>")));
                if wide && v.contains(".parse") {
                    self.reaches_parameter(v, &is_request_type, &mut origins);
                }
                !origins.is_empty()
            });
            let tested = [">", "<", ".clamp(", ".min(", ".max(", ".abs(", ".checked_", ".unsigned_abs("].iter().any(|t| {
                let uses = format!("{name}{t}");
                body[..at].contains(&uses)
            }) || ["<", ">", "<=", ">=", ".contains(&"].iter().any(|t| {
                body[..at].match_indices(&format!("{t}{name}")).any(|(i, m)| !body.as_bytes().get(i + m.len()).is_some_and(|&c| is_word(c)))
            });
            parsed && !tested
        })
    }

    /// `0..=9 => b'0' + n`: the arm of `match n` bounds the number it computes with.
    fn is_bounded_by_arm(&self, name: &str, code: &str) -> bool {
        let body = self.body();
        // Of a whole `match`, the arm that computes with the number.
        let computes = |s: &&str| ["+", "-", "*", "<<"].iter().any(|op| s.contains(&format!("{op}{name}")) || s.contains(&format!("{name}{op}")));
        let expr = code.split("=>").skip(1).find(computes).or_else(|| code.rsplit("=>").next()).unwrap_or(code);
        // The node text writes `<lit>` for a character.
        let expr = expr.rsplit("<lit>").next().unwrap_or(expr);
        let mut uses = body
            .match_indices(expr)
            .filter(|(at, m)| !(expr.ends_with(name) && body.as_bytes().get(at + m.len()).is_some_and(|&c| is_word(c))))
            .peekable();
        uses.peek().is_some() && uses.all(|(at, _)| {
            let before = &body[..at];
            let Some(arrow) = before.rfind("=>") else { return false };
            let pattern = &before[before[..arrow].rfind([',', '{', '}']).map_or(0, |i| i + 1)..arrow];
            let bounded = pattern.split_once("..=").is_some_and(|(a, b)| {
                [a, b].iter().all(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit() || c == b'_'))
            });
            bounded && before.contains(&format!("match {name}{{"))
        })
    }

    /// Serves requests: it takes what a web framework extracts from one.
    fn is_http_handler(&self) -> bool {
        self.parameters().iter().any(|(_, ty)| is_request_type(ty) || ty.contains("State<") || ty.contains("web::"))
    }
}

/// Start of the expression `a.b(c)` that ends at the end of `s`.
fn receiver_start(s: &str) -> usize {
    let b = s.as_bytes();
    let (mut i, mut depth) = (s.len(), 0usize);
    while i > 0 {
        match b[i - 1] {
            b')' | b']' => depth += 1,
            b'(' | b'[' if depth == 0 => break,
            b'(' | b'[' => depth -= 1,
            c if depth > 0 || is_word(c) || matches!(c, b'.' | b':') => {}
            _ => break,
        }
        i -= 1;
    }
    i
}

/// Names of values in `expr`, including `{name}` captured by a format string. Skips methods,
/// functions, paths, and keywords.
fn identifiers(expr: &str) -> Vec<String> {
    let b = expr.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if let Some(end) = expr.is_char_boundary(i).then(|| literal_at(expr, i)).flatten() {
            for hole in literal_body(&expr[i..end.min(expr.len())]).split('{').skip(1) {
                let name: String = hole.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                if !name.is_empty() && !name.as_bytes()[0].is_ascii_digit() {
                    out.push(name);
                }
            }
            i = end;
            continue;
        }
        if !is_word(b[i]) {
            i += 1;
            continue;
        }
        let from = i;
        while i < b.len() && is_word(b[i]) {
            i += 1;
        }
        let word = &expr[from..i];
        let member = from > 0 && b[from - 1] == b'.' && !(from > 1 && b[from - 2] == b'.');
        let path = expr[i..].starts_with("::") || expr[..from].ends_with("::");
        if !member
            && !path
            && !matches!(b.get(i), Some(b'(' | b'!'))
            && b[from].is_ascii_lowercase() | (b[from] == b'_')
            && !matches!(word, "let" | "mut" | "if" | "else" | "match" | "return" | "move" | "as" | "in" | "for" | "ref"
                | "true" | "false" | "self" | "await" | "while" | "loop" | "_" | "usize" | "u8" | "u16" | "u32" | "u64"
                | "i8" | "i16" | "i32" | "i64" | "f64" | "str")
        {
            out.push(word.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rust_value_text::RustFacts;

    /// Judges `code` as a finding of `rule` in the first function of `src`.
    fn confirmed(rule: &str, src: &str, code: &str, name: &str) -> bool {
        let facts = RustFacts::of_files(vec![src]);
        let scope = FnText::at_line(&facts, src, 1);
        is_confirmed(&Finding { rule, code, name, from_request: false }, Some(&scope))
    }

    #[test]
    fn a_name_after_a_wide_character_is_cut_at_its_start() {
        assert_eq!(word_start("스log"), 3);
        assert_eq!(word_start("a.b_1"), 2);
        assert_eq!(word_start("log"), 0);
        assert_eq!(word_start("log스"), 6);
        assert!(prints("스log(x)"));
    }

    #[test]
    fn a_number_parsed_from_the_input_is_the_callers() {
        let src = "pub fn total(raw: &str, items: &[u8]) -> u32 {\n    let quantity: u32 = raw.parse().unwrap_or(0);\n    let sum = quantity * 250;\n    items[quantity as usize];\n    sum\n}\n";
        assert!(confirmed("rust-integer-overflow", src, "quantity * 250", ""));
        assert!(confirmed("rust-integer-overflow", src, "let sum = quantity * 250;", ""));
        assert!(confirmed("rust-unchecked-index", src, "items[quantity as usize]", ""));
    }

    #[test]
    fn a_copied_value_decides_after_the_lock_is_gone() {
        let spend = "pub fn spend(state: &State, amount: u64) {\n    let balance = *state.balance.lock().unwrap();\n    if balance >= amount {\n        *state.balance.lock().unwrap() -= amount;\n    }\n}\n";
        assert!(confirmed("rust-mutex-toctou", spend, "state.balance.lock()", "lock"));
        let both = "pub fn both(state: &State) -> usize {\n    let a = state.first.lock().unwrap().len();\n    let b = state.second.lock().unwrap().len();\n    a + b\n}\n";
        assert!(!confirmed("rust-mutex-toctou", both, "state.first.lock()", "lock"));
    }
}
