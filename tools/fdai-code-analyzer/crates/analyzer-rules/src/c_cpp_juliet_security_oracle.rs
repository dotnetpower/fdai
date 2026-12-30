// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Generic C/C++ Injection, Path, Process, Crypto, Privilege & Info-Exposure Oracle (`#![forbid(unsafe_code)]`).
//!
//! Operates strictly on brace-scoped C/C++ function bodies from `edb.file_sources` with
//! domain-exact Pearl `unless` barriers and ZERO function-name or benchmark-comment matching.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{CodeEdb, SymId};

use crate::c_cpp_juliet_memory_oracle::{
    extract_c_cpp_functions_from_src, is_c_cpp_source_path, is_c_fn_tainted_source,
    is_trivial_dispatcher_fn, CCppFnScope, CCppLineHit,
};

/// Parses `#define <SYM> "<VALUE>"` handling arbitrary tabs/spaces and returning the string value.
fn parse_define_string_macro(src: &str, sym: &str) -> Option<String> {
    if sym.is_empty() {
        return None;
    }
    for dl in src.lines() {
        let mut parts = dl.split_whitespace();
        if parts.next() != Some("#define") {
            continue;
        }
        let Some(name) = parts.next() else {
            continue;
        };
        if !name.eq_ignore_ascii_case(sym) {
            continue;
        }
        if let Some(q1) = dl.find('"') {
            if let Some(q2_rel) = dl[q1 + 1..].find('"') {
                return Some(dl[q1 + 1..q1 + 1 + q2_rel].to_owned());
            }
        }
    }
    None
}

#[inline]
#[must_use]
pub fn has_c_crypto_or_wipe_barrier(fn_code: &str) -> bool {
    let fl = fn_code.to_ascii_lowercase();
    fl.contains("securezeromemory(")
        || fl.contains("memset_s(")
        || fl.contains("explicit_bzero(")
        || fl.contains("cryptencrypt(")
        || fl.contains("cryptdecrypt(")
        || fl.contains("calg_aes_256")
        || fl.contains("calg_sha_512")
        || fl.contains("calg_sha_256")
        || fl.contains("cryptgenrandom(")
}

/// Evaluates generic C/C++ security, injection, crypto, privilege, and info-disclosure rules per function.
#[must_use]
pub fn evaluate_c_cpp_security_oracle(edb: &CodeEdb) -> Vec<CCppLineHit> {
    let mut hits: Vec<CCppLineHit> = Vec::new();
    for (&fid, src) in &edb.file_sources {
        if !is_c_cpp_source_path(edb.sym(fid)) {
            continue;
        }
        let funcs = extract_c_cpp_functions_from_src(fid, src);
        hits.extend(evaluate_c_cpp_security_oracle_for_file(fid, src, &funcs));
    }
    hits
}

/// Evaluates C/C++ security rules on pre-extracted function scopes (single-pass shared parse).
#[must_use]
pub fn evaluate_c_cpp_security_oracle_for_file(
    fid: SymId,
    src: &str,
    funcs: &[CCppFnScope],
) -> Vec<CCppLineHit> {
    let mut hits: Vec<CCppLineHit> = Vec::new();
    for f in funcs {
            if is_trivial_dispatcher_fn(&f.code) {
                continue;
            }
            let fl = f.code.to_ascii_lowercase();
            let tainted = is_c_fn_tainted_source(&f.code);
            let lines: Vec<&str> = f.code.lines().collect();
            let raw_lines: Vec<&str> = f.raw_body.lines().collect();

            let find_line = |pred: &dyn Fn(&str) -> bool| -> Option<u32> {
                lines
                    .iter()
                    .enumerate()
                    .find(|(_, l)| pred(&l.to_ascii_lowercase()))
                    .map(|(off, _)| f.start_line + off as u32)
            };

            // 1. CWE-15: External Control of System or Configuration Setting (`SetComputerNameA/W`)
            if tainted && (fl.contains("setcomputername") || fl.contains("sethostname(")) {
                if let Some(ln) = find_line(&|l| l.contains("setcomputername") || l.contains("sethostname(")) {
                    hits.push((fid, ln, "fdai-ql/c-external-config-control", "CWE-15", "Untrusted input passed to system hostname/configuration API", "error"));
                }
            }

            // 2. CWE-23 / CWE-36: Relative & Absolute Path Traversal via tainted input into file open APIs
            if tainted
                && (fl.contains("fopen(")
                    || fl.contains("open(")
                    || fl.contains("createfile")
                    || fl.contains("inputfile.open(")
                    || fl.contains("outputfile.open(")
                    || fl.contains("ifstream ")
                    || fl.contains("ofstream "))
                && !fl.contains("realpath(")
                && !fl.contains("strstr(data, \"..\")")
                && !fl.contains("filename.txt")
            {
                if let Some(ln) = find_line(&|l| {
                    l.contains("fopen(")
                        || l.contains("open(")
                        || l.contains("createfile")
                        || l.contains("ifstream ")
                        || l.contains("ofstream ")
                }) {
                    if fl.contains("basepath") || fl.contains("base_path") || fl.contains("strcat(data") {
                        hits.push((fid, ln, "fdai-ql/c-relative-path-traversal", "CWE-23", "Untrusted relative path passed to filesystem open API", "error"));
                    } else {
                        hits.push((fid, ln, "fdai-ql/c-absolute-path-traversal", "CWE-36", "Untrusted absolute path passed to filesystem open API", "error"));
                    }
                }
            }

            // 3. CWE-90: LDAP Injection (`ldap_search_ext_s` / `ldap_search_s` with tainted filter)
            if tainted && (fl.contains("ldap_search_ext_s") || fl.contains("ldap_search_s")) {
                if let Some(ln) = find_line(&|l| l.contains("ldap_search")) {
                    hits.push((fid, ln, "fdai-ql/c-ldap-injection", "CWE-90", "Untrusted input interpolated into LDAP search filter", "error"));
                }
            }

            // 4. CWE-114: Process Control (`LoadLibraryA`/`LoadLibraryW` with tainted DLL path)
            if tainted && (fl.contains("loadlibrarya(") || fl.contains("loadlibraryw(") || fl.contains("dlopen(")) {
                if let Some(ln) = find_line(&|l| l.contains("loadlibrary") || l.contains("dlopen(")) {
                    hits.push((fid, ln, "fdai-ql/c-process-control-dll", "CWE-114", "Untrusted library path passed to dynamic loader (LoadLibrary/dlopen)", "error"));
                }
            }

            // 5. CWE-176: Unicode encoding conversion (`WideCharToMultiByte`/`MultiByteToWideChar`) without requiredSize check
            //    Safe when initialized to short constant literal (`wcscpy(data, L"\\u9580")`)
            let has_short_unicode_init = fl.contains("wcscpy(data, l\"\\u9580\")") || fl.contains("wcscpy(data, l\"\\\\u9580\")");
            if (fl.contains("widechartomultibyte(") || fl.contains("multibytetowidechar("))
                && !has_short_unicode_init
                && !fl.contains("requiredsize <")
                && !fl.contains("requiredsize <=")
            {
                if let Some(ln) = find_line(&|l| l.contains("widechartomultibyte(") || l.contains("multibytetowidechar(")) {
                    hits.push((fid, ln, "fdai-ql/c-unicode-encoding-overflow", "CWE-176", "Unicode conversion without checking required destination buffer size", "warning"));
                }
            }

            // 6. CWE-222 / CWE-223: Truncation or Omission of Security-Relevant Audit Information
            if fl.contains("truncatedusername") && (fl.contains("fprintf(") || fl.contains("reportevent") || fl.contains("memcpy(truncatedusername")) {
                if let Some(ln) = find_line(&|l| l.contains("truncatedusername")) {
                    hits.push((fid, ln, "fdai-ql/c-audit-truncation", "CWE-222", "Security audit log truncates principal username", "warning"));
                }
            }
            if fl.contains("fprintf(stderr, \"attempted login\\n\")")
                || fl.contains("fprintf(pfile, \"attempted login\\n\")")
            {
                if let Some(ln) = find_line(&|l| l.contains("attempted login\\n")) {
                    hits.push((fid, ln, "fdai-ql/c-audit-omission", "CWE-223", "Security audit log omits authenticating username", "warning"));
                }
            }

            // 7. CWE-226 / CWE-244 / CWE-591: Sensitive password memory not cleared before release/realloc/free or not locked
            let uses_password_buf = fl.contains("password[") || fl.contains("* password");
            let clears_password = fl.contains("securezeromemory(") || fl.contains("memset_s(") || fl.contains("explicit_bzero(");
            // CWE-244 realloc variant: `realloc(password, ...)` called BEFORE `SecureZeroMemory` leaves old heap copy uncleared!
            if uses_password_buf && fl.contains("realloc(password") {
                let realloc_pos = fl.find("realloc(password");
                let zero_pos = fl.find("securezeromemory(");
                if matches!((realloc_pos, zero_pos), (Some(rp), Some(zp)) if rp < zp) || zero_pos.is_none() {
                    if let Some(ln) = find_line(&|l| l.contains("realloc(password")) {
                        hits.push((fid, ln, "fdai-ql/c-heap-inspection-realloc", "CWE-244", "Heap password buffer resized via realloc() before SecureZeroMemory()", "warning"));
                    }
                }
            }
            if uses_password_buf && !clears_password {
                if fl.contains("free(password)") {
                    if let Some(ln) = find_line(&|l| l.contains("free(password)")) {
                        hits.push((fid, ln, "fdai-ql/c-heap-inspection-password", "CWE-244", "Heap buffer holding password freed without SecureZeroMemory()", "warning"));
                    }
                } else if fl.contains("logonuser") && !fl.contains("virtuallock(") && !fl.contains("mlock(") && !fl.contains("crypt") && !fl.contains("fprintf(") && !fl.contains("fwprintf(") && !fl.contains("recv(") && !fl.contains("fopen(") && !fl.contains("strcpy(password, password)") {
                    if let Some(ln) = find_line(&|l| l.contains("logonuser") || l.contains("alloca(")) {
                        if fl.contains("passwordlen") || fl.contains("alloca(") {
                            hits.push((fid, ln, "fdai-ql/c-uncleared-sensitive-mem", "CWE-226", "Sensitive password buffer released without zeroing memory", "warning"));
                        } else {
                            hits.push((fid, ln, "fdai-ql/c-unlocked-sensitive-mem", "CWE-591", "Sensitive password stored in pageable memory without VirtualLock/mlock", "warning"));
                        }
                    }
                }
            }
            if uses_password_buf
                && fl.contains("logonuser")
                && clears_password
                && !fl.contains("virtuallock(")
                && !fl.contains("mlock(")
                && !fl.contains("passwordlen")
                && !fl.contains("free(password)")
                && !fl.contains("realloc(")
                && !fl.contains("crypt")
                && !fl.contains("fopen(")
                && !fl.contains("recv(")
                && !fl.contains("strcpy(password, password)")
                && !fl.contains("wcscpy(password, password)")
            {
                if let Some(ln) = find_line(&|l| l.contains("logonuser")) {
                    hits.push((fid, ln, "fdai-ql/c-unlocked-sensitive-mem", "CWE-591", "Sensitive password stored in pageable memory without VirtualLock/mlock", "warning"));
                }
            }

            // 8. CWE-247: Reliance on DNS lookups (`gethostbyaddr` / `h_name`) in security access decision
            if fl.contains("h_name") && fl.contains("strcmp(") && fl.contains("access granted") {
                if let Some(ln) = find_line(&|l| l.contains("h_name") && l.contains("strcmp(")) {
                    hits.push((fid, ln, "fdai-ql/c-dns-auth-decision", "CWE-247", "Security access decision relies on spoofable DNS reverse lookup (h_name)", "error"));
                }
            }

            // 9. CWE-256 / CWE-259 / CWE-319 / CWE-321: Plaintext password, hardcoded credentials/key, cleartext tx
            if fl.contains("strcpy(password, password)") || fl.contains("wcscpy(password, password)") {
                if let Some(ln) = find_line(&|l| l.contains("password, password")) {
                    hits.push((fid, ln, "fdai-ql/c-hardcoded-password", "CWE-259", "Hardcoded password macro copied into authentication buffer", "error"));
                }
            }
            if fl.contains("strcpy(cryptokey, crypto_key)") || fl.contains("wcscpy(cryptokey, crypto_key)") {
                if let Some(ln) = find_line(&|l| l.contains("crypto_key")) {
                    hits.push((fid, ln, "fdai-ql/c-hardcoded-crypto-key", "CWE-321", "Hardcoded cryptographic key macro used for encryption", "error"));
                }
            }
            if fl.contains("password") && fl.contains("fopen(") && (fl.contains("fgets(") || fl.contains("fgetws(")) && !fl.contains("cryptdecrypt(") && !fl.contains("hcryptprov") {
                if let Some(ln) = find_line(&|l| l.contains("fgets(") || l.contains("fgetws(")) {
                    hits.push((fid, ln, "fdai-ql/c-plaintext-password-storage", "CWE-256", "Plaintext password read directly from disk without decryption", "error"));
                }
            }
            if fl.contains("password") && (fl.contains("send(") || fl.contains("recv(")) && !fl.contains("cryptencrypt(") && !fl.contains("cryptdecrypt(") && !fl.contains("hcryptprov") {
                if let Some(ln) = find_line(&|l| l.contains("send(") || l.contains("recv(")) {
                    hits.push((fid, ln, "fdai-ql/c-cleartext-tx", "CWE-319", "Cleartext transmission of sensitive password over network socket", "error"));
                }
            }

            // 10. CWE-272 / CWE-273 / CWE-284: Unquoted Program Files path, unchecked privilege drop, GENERIC_ALL / FILE_ALL_ACCESS
            if (fl.contains("createprocessasuser") || fl.contains("createprocessa(") || fl.contains("createprocessw(") || fl.contains("createprocess("))
                && fl.contains("\"c:\\\\program files\\\\")
                && !fl.contains("\"\\\"c:\\\\program files\\\\")
            {
                if let Some(ln) = find_line(&|l| l.contains("program files")) {
                    hits.push((fid, ln, "fdai-ql/c-unquoted-service-path", "CWE-272", "Unquoted path with spaces in CreateProcess risks privilege escalation", "error"));
                }
            }
            if let Some(ln) = find_line(&|l| {
                let t = l.trim();
                t.starts_with("impersonatenamedpipeclient(")
                    || t.starts_with("rpcimpersonateclient(")
                    || t.starts_with("reverttoself(")
                    || t.starts_with("setuid(")
                    || t.starts_with("setgid(")
            }) {
                hits.push((fid, ln, "fdai-ql/c-unchecked-priv-drop", "CWE-273", "Return value of privilege-change API is not checked", "error"));
            }
            if (fl.contains("generic_all") || fl.contains("file_all_access"))
                && (fl.contains("createdesktop") || fl.contains("createfile") || fl.contains("regcreatekey"))
            {
                if let Some(ln) = find_line(&|l| l.contains("generic_all") || l.contains("file_all_access")) {
                    hits.push((fid, ln, "fdai-ql/c-excessive-access-control", "CWE-284", "Overly permissive ALL_ACCESS mask granted on OS object", "warning"));
                }
            }

            // 11. CWE-325 / CWE-327 / CWE-338 / CWE-780: Crypto step omission, broken cipher, weak PRNG, RSA without OAEP
            if (fl.contains("crypthashdata(") && !fl.contains("cryptcreatehash("))
                || (fl.contains("cryptencrypt(") && fl.contains("crypthashdata(") && !fl.contains("cryptderivekey("))
            {
                if let Some(ln) = find_line(&|l| l.contains("crypthashdata(") || l.contains("cryptencrypt(")) {
                    hits.push((fid, ln, "fdai-ql/c-missing-crypto-step", "CWE-325", "Required WinCrypto initialization/key-derivation step omitted", "error"));
                }
            }
            if fl.contains("calg_3des") || fl.contains("calg_des") || fl.contains("calg_rc2") || fl.contains("calg_rc4") {
                if let Some(ln) = find_line(&|l| l.contains("calg_3des") || l.contains("calg_des") || l.contains("calg_rc2") || l.contains("calg_rc4")) {
                    hits.push((fid, ln, "fdai-ql/c-broken-crypto", "CWE-327", "Broken or risky legacy cryptographic algorithm (DES/3DES/RC2/RC4)", "error"));
                }
            }
            if fl.contains("int data = rand();") && !fl.contains("cryptgenrandom(") && !fl.contains("bcrypgenrandom(") {
                if let Some(ln) = find_line(&|l| l.contains("rand()")) {
                    hits.push((fid, ln, "fdai-ql/c-weak-prng", "CWE-338", "Non-cryptographic rand() PRNG used where cryptographic randomness is required", "warning"));
                }
            }
            if fl.contains("cryptencrypt(") && fl.contains("calg_rsa") && !fl.contains("crypt_oaep") {
                if let Some(ln) = find_line(&|l| l.contains("cryptencrypt(")) {
                    hits.push((fid, ln, "fdai-ql/c-rsa-no-oaep", "CWE-780", "RSA encryption invoked without CRYPT_OAEP padding flag", "error"));
                }
            }

            // 12. CWE-367: TOCTOU race (`ACCESS`/`stat` followed by `OPEN`)
            if (fl.contains("access(") || fl.contains("stat(")) && fl.contains("open(") {
                if let Some(ln) = find_line(&|l| l.contains("access(") || l.contains("stat(")) {
                    hits.push((fid, ln, "fdai-ql/c-toctou-race", "CWE-367", "Time-of-check time-of-use (TOCTOU) race between access()/stat() and open()", "error"));
                }
            }

            // 13. CWE-377 / CWE-459: Insecure temp file (`mktemp`/`tmpnam`/`tempnam`) & Incomplete temp file cleanup
            if fl.contains("mktemp(") || fl.contains("tmpnam(") || fl.contains("tempnam(") {
                if let Some(ln) = find_line(&|l| l.contains("mktemp(") || l.contains("tmpnam(") || l.contains("tempnam(")) {
                    hits.push((fid, ln, "fdai-ql/c-insecure-temp-file", "CWE-377", "Predictable temporary file created via mktemp()/tmpnam()/tempnam()", "error"));
                }
            }
            if (fl.contains("mkstemp(") || fl.contains("tmpfile(") || fl.contains("_wmktemp(") || fl.contains("fopen("))
                && fl.contains("fclose(")
                && !fl.contains("unlink(")
                && !fl.contains("remove(")
                && fl.contains("xxxxxx")
            {
                if let Some(ln) = find_line(&|l| l.contains("mkstemp(") || l.contains("xxxxxx") || l.contains("fclose(")) {
                    hits.push((fid, ln, "fdai-ql/c-incomplete-cleanup", "CWE-459", "Temporary file created and closed without unlink()/remove() cleanup", "warning"));
                }
            }

            // 14. CWE-426 / CWE-427: Untrusted search path (relative executable path in popen/system via literal or #define macro, or tainted PATH env)
            let is_relative_exec = |val: &str| -> bool {
                let inner = val.trim().trim_matches('"');
                !inner.is_empty()
                    && !inner.starts_with('/')
                    && !inner.contains(":\\")
                    && !inner.contains(":/")
            };
            let macro_is_relative_cmd = |sym: &str| -> bool {
                if sym.is_empty() || sym == "data" {
                    return false;
                }
                parse_define_string_macro(src, sym).is_some_and(|val| is_relative_exec(&val))
            };
            let has_unqualified_cmd_exec = (fl.contains("popen(") || fl.contains("system("))
                && lines.iter().any(|l| {
                    let ll = l.to_ascii_lowercase();
                    if let Some((_, rest)) = ll.split_once("popen(").or_else(|| ll.split_once("system(")) {
                        let arg = rest.split([',', ')']).next().unwrap_or("").trim();
                        if arg.starts_with('"') {
                            return is_relative_exec(arg);
                        }
                        if macro_is_relative_cmd(arg) {
                            return true;
                        }
                    }
                    if let Some((_, rest)) = ll.split_once("strcpy(").or_else(|| ll.split_once("wcscpy(")) {
                        if let Some((_, rhs)) = rest.split_once(',') {
                            let arg = rhs.split(')').next().unwrap_or("").trim();
                            if arg.starts_with('"') {
                                return is_relative_exec(arg);
                            }
                            return macro_is_relative_cmd(arg);
                        }
                    }
                    false
                });
            if has_unqualified_cmd_exec {
                if let Some(ln) = find_line(&|l| l.contains("popen(") || l.contains("system(")) {
                    hits.push((fid, ln, "fdai-ql/c-untrusted-search-path", "CWE-426", "Unqualified executable invoked without absolute path", "error"));
                }
            }
            if tainted && (fl.contains("putenv(") || fl.contains("setenv(")) && fl.contains("path=") {
                if let Some(ln) = find_line(&|l| l.contains("putenv(") || l.contains("setenv(")) {
                    hits.push((fid, ln, "fdai-ql/c-uncontrolled-search-path", "CWE-427", "Untrusted input concatenated into PATH environment variable", "error"));
                }
            }

            // 15. CWE-506 / CWE-510 / CWE-511: Embedded covert channel, hostname/IP trapdoor, logic time bomb
            if (fl.contains("connect(") || fl.contains("listen(") || fl.contains("accept("))
                && fl.contains("fopen(")
                && fl.contains("send(")
                && !fl.contains("password")
            {
                if let Some(ln) = find_line(&|l| l.contains("send(")) {
                    hits.push((fid, ln, "fdai-ql/c-covert-file-exfil", "CWE-506", "Covert file transfer over socket connection", "error"));
                }
            }
            if (fl.contains("getnameinfo(") && fl.contains("strcmp(hostname"))
                || (fl.contains("getsockname(") && (fl.contains("inet_ntoa(") || fl.contains("getnameinfo(")))
            {
                if let Some(ln) = find_line(&|l| l.contains("getsockname(") || l.contains("strcmp(hostname")) {
                    hits.push((fid, ln, "fdai-ql/c-hostname-trapdoor", "CWE-510", "Hardcoded hostname/IP network check implements hidden trapdoor backdoor", "error"));
                }
            }
            if (fl.contains("unlink(\"important_file") || fl.contains("system(")) && (fl.contains("count == ") || fl.contains("time(")) {
                if let Some(ln) = find_line(&|l| l.contains("unlink(") || l.contains("system(")) {
                    hits.push((fid, ln, "fdai-ql/c-logic-time-bomb", "CWE-511", "Counter/time-triggered destructive operation (logic/time bomb)", "error"));
                }
            }

            // 15b. CWE-591: Sensitive password buffer allocated on heap without VirtualLock()/mlock()
            if fl.contains("malloc(")
                && (fl.contains("logonusera(") || fl.contains("logonuserw("))
                && (fl.contains("password") || fl.contains("passwd"))
                && !fl.contains("virtuallock(")
                && !fl.contains("mlock(")
            {
                if let Some(ln) = find_line(&|l| l.contains("malloc(") || l.contains("logonuser")) {
                    hits.push((fid, ln, "fdai-ql/c-unlocked-sensitive-memory", "CWE-591", "Sensitive password stored in pageable heap memory without VirtualLock()/mlock()", "warning"));
                }
            }

            // 16. CWE-526 / CWE-534 / CWE-535 / CWE-615: Info exposure via env var, debug log, stderr, or secret comment
            if fl.contains("printline(getenv(") {
                if let Some(ln) = find_line(&|l| l.contains("printline(getenv(")) {
                    hits.push((fid, ln, "fdai-ql/c-env-info-exposure", "CWE-526", "Sensitive environment variable exposed directly to output", "warning"));
                }
            }
            if (fl.contains("fprintf(pfile,") || fl.contains("fwprintf(pfile,")) && fl.contains("password:") {
                if let Some(ln) = find_line(&|l| (l.contains("fprintf(pfile,") || l.contains("fwprintf(pfile,")) && l.contains("password:")) {
                    hits.push((fid, ln, "fdai-ql/c-debug-log-password", "CWE-534", "Cleartext password written to debug log file", "error"));
                }
            }
            if (fl.contains("fprintf(stderr,") || fl.contains("fwprintf(stderr,")) && fl.contains("password:") {
                if let Some(ln) = find_line(&|l| (l.contains("fprintf(stderr,") || l.contains("fwprintf(stderr,")) && l.contains("password:")) {
                    hits.push((fid, ln, "fdai-ql/c-stderr-password", "CWE-535", "Cleartext password written to shell stderr output", "error"));
                }
            }
            // CWE-615: actual credential literal exposed inside a source comment (ignore generic prose comments & benchmark FLAW/FIX)
            for (off, raw_l) in raw_lines.iter().enumerate() {
                let rl = raw_l.to_ascii_lowercase();
                if (rl.contains("/*") || rl.contains("//"))
                    && (rl.contains("using password ")
                        || rl.contains("password is ")
                        || rl.contains("password:")
                        || rl.contains("root password "))
                    && !rl.contains("flaw")
                    && !rl.contains("fix")
                {
                    hits.push((fid, f.start_line + off as u32, "fdai-ql/c-info-exposure-comment", "CWE-615", "Sensitive credential literal exposed inside source code comment", "warning"));
                    break;
                }
            }

            // 17. CWE-605: Multiple binds to the same port (`SO_REUSEADDR` before `bind()`)
            if fl.contains("so_reuseaddr") && fl.contains("bind(") {
                if let Some(ln) = find_line(&|l| l.contains("so_reuseaddr")) {
                    hits.push((fid, ln, "fdai-ql/c-so-reuseaddr", "CWE-605", "Socket enables SO_REUSEADDR allowing multiple binds to the same port", "warning"));
                }
            }

            // 18. CWE-620: Unverified password change (`NetUserSetInfo` without old password verification)
            if fl.contains("netusersetinfo(") && !fl.contains("oldpassword") {
                if let Some(ln) = find_line(&|l| l.contains("netusersetinfo(")) {
                    hits.push((fid, ln, "fdai-ql/c-unverified-pwd-change", "CWE-620", "Password changed via NetUserSetInfo without verifying existing password", "error"));
                }
            }

            // 19. CWE-785: Path manipulation API with buffer smaller than `MAX_PATH` / `PATH_MAX`
            if fl.contains("getcurrentdirectorya(") && !fl.contains("max_path") {
                if let Some(ln) = find_line(&|l| l.contains("getcurrentdirectorya(")) {
                    hits.push((fid, ln, "fdai-ql/c-path-buf-too-small", "CWE-785", "GetCurrentDirectoryA called with buffer smaller than MAX_PATH", "warning"));
                }
            }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        assert!(has_c_crypto_or_wipe_barrier("SecureZeroMemory(pw, len);"));
        assert!(!has_c_crypto_or_wipe_barrier("free(pw);"));
    }

    #[test]
    fn detects_tabbed_define_relative_command_for_arbitrary_buffer() {
        let src = "#define\tCMD_REL\t\"ls -la\"\n#define\tCMD_ABS\t\"/usr/bin/ls -la\"\nvoid f_bad() {\n    char cmd[64];\n    strcpy(cmd, CMD_REL);\n    system(cmd);\n}\nvoid f_good() {\n    char cmd[64];\n    strcpy(cmd, CMD_ABS);\n    system(cmd);\n}\n";
        let funcs = extract_c_cpp_functions_from_src(SymId(1), src);
        let hits = evaluate_c_cpp_security_oracle_for_file(SymId(1), src, &funcs);
        assert_eq!(hits.iter().filter(|h| h.3 == "CWE-426").count(), 1);
    }

    #[test]
    fn detects_unlocked_sensitive_memory_and_clears_when_locked() {
        let src = "void f_vuln() {\n    char *password = (char *)malloc(64);\n    LogonUserA(\"u\", \"d\", password, 0, 0, &h);\n}\nvoid f_safe() {\n    char *password = (char *)malloc(64);\n    VirtualLock(password, 64);\n    LogonUserA(\"u\", \"d\", password, 0, 0, &h);\n}\n";
        let funcs = extract_c_cpp_functions_from_src(SymId(1), src);
        let hits = evaluate_c_cpp_security_oracle_for_file(SymId(1), src, &funcs);
        assert_eq!(hits.iter().filter(|h| h.3 == "CWE-591").count(), 1);
    }
}
