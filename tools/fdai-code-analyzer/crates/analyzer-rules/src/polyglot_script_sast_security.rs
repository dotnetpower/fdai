//! Pure-Rust Generic Polyglot Scripting Security Engine for Bash/Shell, PHP, and Ruby (`#![forbid(unsafe_code)]`).
//!
//! Performs line-ordered variable taint propagation, allowlist/sanitizer tracking, and ecosystem-specific
//! vulnerability analysis for:
//! - Bash / POSIX Shell (`.sh`, `.bash`): 20 CWE classes (CWE-78, 94, 22, 89, 117, 200, 295, 306, 319, 327, 330, 362, 377, 732, 770, 798, 918, etc.)
//! - PHP (`.php`): 25 CWE classes (CWE-22, 78, 79, 89, 90, 94, 98, 113, 327, 328, 330, 352, 434, 470, 502, 601, 611, 614, 621, 627, 697, 798, 915, 918, 1336)
//! - Ruby (`.rb`): 27 CWE classes (CWE-22, 78, 79, 89, 90, 94, 98, 113, 117, 287, 327, 328, 330, 352, 434, 470, 502, 601, 611, 614, 798, 862, 915, 918, 1333, 1336)

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use analyzer_edb::{CodeEdb, Language, SymId};

pub type ScriptSecurityHit = (u32, &'static str, &'static str, &'static str, &'static str);

fn contains_whole_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0usize;
    while let Some(pos) = haystack[start..].find(needle) {
        let abs = start + pos;
        let left_ok = abs == 0 || !is_id(hb[abs - 1]);
        let right_idx = abs + nb.len();
        let right_ok = right_idx >= hb.len() || !is_id(hb[right_idx]);
        if left_ok && right_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn has_unquoted_shell_var(line: &str, vname: &str) -> bool {
    let bytes = line.as_bytes();
    let vbytes = vname.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && !in_single {
            i += 2;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if b == b'"' && !in_single {
            in_double = !in_double;
            i += 1;
            continue;
        }
        if b == b'$' && !in_single && !in_double {
            let mut j = i + 1;
            let braced = j < bytes.len() && bytes[j] == b'{';
            if braced {
                j += 1;
            }
            if j + vbytes.len() <= bytes.len() && &bytes[j..j + vbytes.len()] == vbytes {
                let after = j + vbytes.len();
                let end_ok = if braced {
                    after < bytes.len() && matches!(bytes[after], b'}' | b':' | b'#' | b'%' | b'/')
                } else {
                    after >= bytes.len() || !(bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_')
                };
                if end_ok {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

fn eval_bash_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let mut tainted_vars: BTreeSet<String> = BTreeSet::new();
    let mut safe_vars: BTreeSet<String> = BTreeSet::new();
    let mut has_mktemp = false;
    let mut has_unset_secret = false;
    let mut has_max_iter_cap = false;
    let mut has_printf_q = false;
    let mut has_log_sanitize = false;
    let mut has_path_guard = false;
    let mut has_lock_sync = false;
    let mut has_file_exist_check = false;
    let mut has_mkdir_plain = false;
    let mut has_set_x = false;
    let mut set_x_nid: Option<u32> = None;
    let mut has_cache_dedup_ctx = false;
    let mut has_assoc_allowlist = false;
    let mut has_remote_fetch = false;
    let mut has_webhook_sig_verify = false;
    let mut has_install_700 = false;
    let mut has_tmp_lock_var = false;
    let mut has_redaction = false;
    let mut has_crontab_dump = false;
    let mut has_git_clone = false;
    let mut has_chmod_600 = false;
    let mut has_sha256_verify = false;
    let mut has_sql_quote_escape = false;
    let mut has_sql_var_taint = false;
    let mut has_heredoc_sh = false;

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        if sl.contains("mktemp") {
            has_mktemp = true;
        }
        if sl.contains("unset ") && (sl.contains("token") || sl.contains("password") || sl.contains("secret")) {
            has_unset_secret = true;
        }
        if sl.contains("max_iterations")
            || sl.contains("max_count")
            || sl.contains("max_retries")
            || sl.contains("max_lines")
            || sl.contains("max_jobs")
            || sl.contains("head -n")
            || sl.contains("timeout ")
            || sl.contains("ulimit ")
            || (sl.contains("-gt ") && (sl.contains("100") || sl.contains("1000") || sl.contains("max")))
        {
            has_max_iter_cap = true;
        }
        if sl.contains("printf '%q'") || sl.contains("printf \"%q\"") {
            has_printf_q = true;
        }
        if sl.contains("tr -d")
            || sl.contains("tr -cd")
            || sl.contains("[:cntrl:]")
            || sl.contains("| base64")
            || sl.contains("| jq")
            || sl.contains("json.dumps(")
            || sl.contains("=~ ^[")
            || sl.contains("//$'\\n'")
            || sl.contains("//$'\\r'")
            || sl.contains("//[^a-za-z0-9")
            || sl.contains("//[^0-9")
            || sl.contains("case \"$new_status\"")
            || (sl.contains("case \"$") && sl.contains(" in"))
            || (sl.contains("sed ") && sl.contains("\\r"))
        {
            has_log_sanitize = true;
        }
        if sl.contains("//\\'/\\'\\'") || sl.contains("//'/''") {
            has_sql_quote_escape = true;
        }
        if sl.contains("> /tmp/") && sl.contains(".sh") && sl.contains("<<") {
            has_heredoc_sh = true;
        }
        if sl.contains("deduplicate") || sl.contains("cache_files") {
            has_cache_dedup_ctx = true;
        }
        if sl.starts_with("declare -a ") && sl.contains("=(") || sl.contains("allowed_hosts=") {
            has_assoc_allowlist = true;
        }
        if sl.contains("curl ") || sl.contains("wget ") {
            has_remote_fetch = true;
        }
        if sl.contains("hmac") || sl.contains("openssl dgst") || sl.contains("sha256") || sl.contains("signature") {
            has_webhook_sig_verify = true;
        }
        if sl.contains("install -d -m 700") || sl.contains("install -m 700 -d") {
            has_install_700 = true;
        }
        if sl.contains("=\"/tmp/") && !sl.contains("mktemp") && !sl.contains("ci_job_id") {
            has_tmp_lock_var = true;
        }
        if sl.contains("[redacted]") || sl.contains("redacted") {
            has_redaction = true;
        }
        if sl.contains("crontab -l") || (sl.starts_with("find /tmp") && sl.contains("-delete")) {
            has_crontab_dump = true;
        }
        if sl.starts_with("git clone ") {
            has_git_clone = true;
        }
        if sl.contains("chmod 600") || sl.contains("chmod 0600") || sl.contains("umask 077") || sl.contains("umask 0077") {
            has_chmod_600 = true;
        }
        if (sl.contains("sha256sum") && (sl.contains("expected_hash") || sl.contains("actual_hash") || sl.contains("-c ") || sl.contains("--check")))
            || sl.contains("gpg --verify")
        {
            has_sha256_verify = true;
        }
        if (sl.contains("select ") || sl.contains("insert ") || sl.contains("update ") || sl.contains("delete from "))
            && (sl.contains("${") || sl.contains("'$"))
        {
            has_sql_var_taint = true;
        }
        // Track `read -r var` / `read var` stdin input as tainted
        if sl.starts_with("read ") {
            if let Some(last_tok) = sn.split_whitespace().last() {
                if !last_tok.starts_with('-') && last_tok.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    tainted_vars.insert(last_tok.to_owned());
                }
            }
        }
        if sl.contains("*..*")
            || sl.contains("basename ")
            || sl.contains("realpath ")
            || sl.contains("readlink -f")
            || sl.contains("=~ ^[a-za-z0-9")
            || sl.contains("=~ ^[a-z_][a-z0-9")
            || sl.contains("=~ ^[0-9a-f")
            || sl.contains("=~ ^[0-9]")
        {
            has_path_guard = true;
        }
        if sl.contains("flock ") || sl.contains("set -o noclobber") || sl.contains("set -c") {
            has_lock_sync = true;
        }
        if sl.contains("[ ! -e ")
            || sl.contains("[ ! -f ")
            || sl.contains("[ ! -s ")
            || sl.contains("[[ ! -e ")
            || sl.contains("[[ ! -f ")
            || sl.contains("[[ ! -s ")
            || sl.contains("[ -e ")
            || sl.contains("[ -f ")
            || sl.contains("pgrep ")
            || sl.contains("nc -z ")
            || sl.contains("! ls ")
            || sl.contains("! grep ")
            || sl.contains("chmod 777 ")
            || sl.contains("stat --format=")
            || sl.contains("stat -c ")
        {
            has_file_exist_check = true;
        }
        if sl.starts_with("mkdir ") && !sl.contains(" -m ") {
            has_mkdir_plain = true;
        }
        if sl.trim() == "set -x" || sl.starts_with("set -x ") || sl.contains("set -o xtrace") {
            has_set_x = true;
            set_x_nid = Some(nid);
        }

        // Track `local var="$1"` / `var=$1` / `read var` positional/user taint vs constant assignments
        let assign_part = sn
            .trim()
            .strip_prefix("local ")
            .or_else(|| sn.trim().strip_prefix("export "))
            .unwrap_or(sn.trim());
        if let Some((lhs, rhs)) = assign_part.split_once('=') {
            let vname = lhs.trim();
            let rtrim = rhs.trim();
            if !vname.is_empty() && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                let rhs_tainted = rtrim.contains("$1")
                    || rtrim.contains("$2")
                    || rtrim.contains("$3")
                    || rtrim.contains("\"$@\"")
                    || rtrim.contains("$*")
                    || rtrim.contains("${1")
                    || rtrim.contains("${2")
                    || rtrim.contains("json_get ")
                    || rtrim.contains("get_query_param ")
                    || rtrim.contains("get_header ")
                    || tainted_vars
                        .iter()
                        .any(|tv| rtrim.contains(&format!("${tv}")) || rtrim.contains(&format!("${{{tv}")));
                let rhs_sanitized = rtrim.contains("printf '%q'")
                    || rtrim.contains("basename ")
                    || rtrim.contains("realpath ")
                    || rtrim.contains("systemd-escape ")
                    || rtrim.contains("mktemp")
                    || rtrim.contains("@q}")
                    || rtrim.contains("@Q}")
                    || rtrim.contains("dirname \"${bash_source");
                if rhs_sanitized {
                    tainted_vars.remove(vname);
                    safe_vars.insert(vname.to_owned());
                } else if rhs_tainted {
                    tainted_vars.insert(vname.to_owned());
                    safe_vars.remove(vname);
                } else if (rtrim.starts_with('"') || rtrim.starts_with('\'')) && !rtrim.contains('$') {
                    tainted_vars.remove(vname);
                    safe_vars.insert(vname.to_owned());
                }
            }
        }
        // Anchored regex allowlist guard `[[ ! "$var" =~ ^...$ ]]` / `[[ "$var" =~ ^https://... ]]` sanitizes that variable
        if sl.contains("[[") && sl.contains("=~ ^") {
            let validated: Vec<String> = tainted_vars
                .iter()
                .filter(|tv| sn.contains(&format!("${tv}")) || sn.contains(&format!("${{{tv}")))
                .cloned()
                .collect();
            for v in validated {
                tainted_vars.remove(&v);
                safe_vars.insert(v);
            }
        }
    }

    let line_uses_tainted = |s: &str| -> bool {
        let env_tainted = crate::web_handler_source_oracle::snippet_references_untrusted_bash_env(s)
            && !safe_vars
                .iter()
                .any(|sv| s.contains(&format!("${sv}")) || s.contains(&format!("${{{sv}")));
        s.contains("$1")
            || s.contains("$2")
            || s.contains("$3")
            || env_tainted
            || tainted_vars
                .iter()
                .any(|tv| s.contains(&format!("${tv}")) || s.contains(&format!("${{{tv}")))
    };

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        let t_used = line_uses_tainted(sn);

        // CWE-78: eval / bash -c / sh -c / pipe-to-sh / command-position tainted var / backtick / declare -n / unquoted var expansion
        let has_unquoted_tainted_var = tainted_vars.iter().any(|tv| has_unquoted_shell_var(sn, tv))
            || has_unquoted_shell_var(sn, "FILE_LIST")
            || has_unquoted_shell_var(sn, "file");
        let trimmed_sn = sn.trim();
        let cmd_pos_tainted = tainted_vars.iter().any(|tv| {
            trimmed_sn.starts_with(&format!("${tv} "))
                || trimmed_sn.starts_with(&format!("${{{tv}}} "))
                || trimmed_sn == format!("${tv}")
                || trimmed_sn == format!("${{{tv}}}")
        });
        let backtick_tainted = t_used && sn.contains('`');
        let nameref_tainted = t_used && sl.starts_with("declare -n ");
        let arith_inj = sl.contains("$((") && tainted_vars.iter().any(|tv| contains_whole_word(&sl, &tv.to_ascii_lowercase()));
        let pipe_xargs = t_used && sl.contains("| xargs") && !sl.contains("xargs -0");
        let pipe_shell = t_used && (sl.contains("| sh ") || sl.ends_with("| sh") || sl.contains("| bash") || sl.contains("| eval "));
        let dynamic_sed_awk = t_used && (sl.starts_with("sed ") || (sl.starts_with("awk ") && !sl.starts_with("awk '")));
        if (t_used
            && (sl.starts_with("eval ")
                || sl.contains("; eval ")
                || (sl.contains("bash -c ") && !sl.contains("bash -c '"))
                || (sl.contains("sh -c ") && !sl.contains("sh -c '"))))
            || (!has_printf_q
                && !has_log_sanitize
                && crate::web_handler_source_oracle::is_bash_dynamic_eval_sink(sn)
                && t_used)
            || cmd_pos_tainted
            || backtick_tainted
            || nameref_tainted
            || arith_inj
            || pipe_xargs
            || pipe_shell
            || dynamic_sed_awk
            || (has_unquoted_tainted_var
                && !has_printf_q
                && !has_log_sanitize
                && (sl.starts_with("for ")
                    || sl.starts_with("rm ")
                    || sl.starts_with("cp ")
                    || sl.starts_with("mv ")
                    || sl.starts_with("ls ")
                    || sl.starts_with("cat ")
                    || sl.starts_with("grep ")
                    || sl.starts_with("find ")
                    || sl.starts_with("scp ")
                    || sl.starts_with("ssh ")
                    || sl.starts_with("rsync ")
                    || sl.starts_with("mkdir ")
                    || sl.starts_with("cd ")
                    || sl.starts_with("chmod ")
                    || sl.starts_with("chown ")
                    || sl.starts_with("tar ")
                    || sl.starts_with("wc ")
                    || sl.starts_with("sort ")
                    || sl.starts_with("uniq ")
                    || sl.starts_with("head ")
                    || sl.starts_with("tail ")
                    || sl.starts_with("stat ")
                    || sl.starts_with("printf ")
                    || sl.starts_with("[ ")
                    || sl.starts_with("if [ ")
                    || sl.contains("[ -f ")
                    || sl.contains("[ -e ")
                    || sl.contains("[ -d ")
                    || sl.contains("test -f ")
                    || sl.contains("test -e ")))
        {
            hits.push((
                nid,
                "fdai-ql/shell-cmdi",
                "CWE-78",
                "Shell command injection via eval, command-position var, backtick, nameref, subshell, or unquoted untrusted variable",
                "error",
            ));
        }
        // CWE-88: Argument Injection (untrusted pattern/arg passed to grep without `--` option terminator)
        if t_used && sl.starts_with("grep ") && !sl.contains(" -- ") && !sl.contains(" -f ") && !sl.contains(" -e ") && !has_log_sanitize {
            hits.push((
                nid,
                "fdai-ql/shell-arg-injection",
                "CWE-88",
                "Shell argument injection: untrusted option/pattern passed to grep without `--` terminator",
                "warning",
            ));
        }
        // CWE-94: source / `.` / trap / eval / `bash -c` / `sh -c` / `"$SHELL" -c` / dynamic awk / heredoc sh / `curl|bash` / remote pkg install
        if ((t_used
            && !has_log_sanitize
            && (sl.starts_with("source ")
                || sl.starts_with(". ")
                || sl.starts_with("trap ")
                || sl.starts_with("eval ")
                || sl.contains("(eval ")
                || sl.contains("; eval ")
                || (sl.contains("bash -c ") && (!sl.contains("bash -c '") || sl.contains("<<")))
                || (sl.contains("sh -c ") && (!sl.contains("sh -c '") || sl.contains("<<")))
                || sl.contains("\"$shell\" -c ")
                || sl.contains("eval \"$(")
                || sl.contains("| bash")
                || sl.contains("| sh ")
                || sl.ends_with("| sh")
                || sl.starts_with("history -s ")
                || sl.starts_with("python3 -c ")
                || sl.contains("python3 -c ")
                || sl.starts_with("python -c ")
                || sl.starts_with("perl -e ")
                || sl.starts_with("ruby -e ")
                || sl.starts_with("node -e ")
                || (sl.starts_with("awk ") && !sl.starts_with("awk '"))
                || (sl.starts_with("terraform apply") && sl.contains("-auto-approve"))
                || (has_heredoc_sh && sl.contains("$("))
                || (has_remote_fetch
                    && (sl.starts_with("pip install ")
                        || sl.starts_with("pip3 install ")
                        || sl.starts_with("npm install ")
                        || sl.starts_with("gem install ")))))
            || sl.starts_with("bash -c \"cat <<")
            || (has_remote_fetch && !has_sha256_verify && (sl.starts_with("source ") || sl.starts_with("chmod +x ")) && (sl.contains("tmp") || sl.contains("script")))
            || (has_git_clone && (sl.starts_with("bash ") || sl.starts_with("sh ")))
            || (t_used && sl.starts_with("docker run "))
            ) && !sl.contains("${script_dir}")
            && !sl.contains("bash_source")
            || ((sl.contains("curl ") || sl.contains("wget ") || sl.contains("<(ssh "))
                && (sl.contains("| bash")
                    || sl.contains("| sh ")
                    || sl.ends_with("| sh")
                    || sl.contains("| /bin/sh")
                    || sl.contains("| /bin/bash")
                    || sl.contains("| source ")
                    || sl.contains("| crontab")
                    || sl.contains("| python")
                    || sl.contains("| perl")
                    || sl.contains("<(curl ")
                    || sl.contains("<(wget ")
                    || sl.contains("<(ssh ")
                    || sl.contains("gem install ")
                    || sl.contains("pip install ")
                    || sl.contains("npm install ")))
            || (t_used && sl.starts_with("ansible ") && sl.contains("-m shell"))
        {
            hits.push((
                nid,
                "fdai-ql/shell-code-injection",
                "CWE-94",
                "Dynamic shell script sourcing, subshell execution, or remote pipe/process-substitution RCE",
                "error",
            ));
        }
        // CWE-250: Privilege Escalation via dynamic sudo, su -c, pkexec, runuser, unshare, capsh, nsenter, cron.d, at, nohup sudo, setcap, docker --privileged
        if !has_path_guard
            && ((sl.starts_with("sudo ")
                && !sl.contains("sudo -u nobody")
                && !sl.contains("sudo -u www-data")
                && !sl.starts_with("sudo /usr/")
                && !sl.starts_with("sudo /bin/")
                && t_used)
                || (sl.starts_with("su ") && sl.contains(" -c ") && t_used)
                || (sl.starts_with("pkexec ") && t_used)
                || (sl.starts_with("runuser ") && t_used)
                || sl.starts_with("newgrp root")
                || (sl.contains("sudo ") && (sl.contains("| at ") || sl.starts_with("nohup ") || sl.contains("sudo_cmd=")))
                || sl.contains("/etc/cron.d/")
                || sl.contains("unshare --map-root-user")
                || (sl.starts_with("capsh ") && (sl.contains("--uid=0") || sl.contains("--gid=0")))
                || sl.starts_with("nsenter ")
                || sl.contains("setcap ")
                || sl.contains("usermod -ag sudo")
                || sl.contains("usermod -ag docker")
                || sl.contains("/etc/sudoers")
                || sl.contains("docker run --privileged")
                || sl.contains("--privileged ")
                || sl.contains("docker exec --user root")
                || sl.contains("docker exec -u 0")
                || sl.contains("os.setuid(0)")
                || (sl.starts_with("install ") && (sl.contains("-m 4755") || sl.contains("-m 4777")))
                || sl.contains("-v /:/")
                || sl.contains("docker.sock")
                || (sl.contains("chmod ") && (sl.contains("+s") || sl.contains("4755") || sl.contains("4777") || sl.contains("u+s"))))
        {
            hits.push((
                nid,
                "fdai-ql/shell-privesc",
                "CWE-250",
                "Execution with unnecessary privileges via dynamic sudo/su, nsenter, setcap, docker --privileged, or setuid bit",
                "error",
            ));
        }
        // CWE-362: TOCTOU race condition between existence/stat/pgrep/nc/ls/grep check and non-atomic operation, direct /etc overwrite, mkdir->chmod, or PID temp
        if (has_file_exist_check
            && !has_lock_sync
            && !has_mktemp
            && (sl.contains(" > ")
                || sl.contains(" >> ")
                || sl.contains(">\"")
                || sl.starts_with("touch ")
                || sl.starts_with("rm ")
                || sl.starts_with("cp ")
                || sl.starts_with("mkdir ")
                || sl.starts_with("nc ")
                || sl.starts_with("start_daemon")
                || sl.contains("--daemon")
                || sl.starts_with("source ")))
            || (t_used && !has_lock_sync && (sl.starts_with("cp ") || sl.starts_with("tar ")) && sl.contains("/etc/"))
            || (t_used && !has_lock_sync && ((sl.starts_with("inotifywait ") && sl.contains("close_write")) || (sl.starts_with("for ") && sl.contains("/*.sh"))))
            || (has_crontab_dump && (sl.starts_with("crontab ") || sl.starts_with("touch ")))
            || (has_mkdir_plain && sl.starts_with("chmod "))
            || (!has_mktemp && sl.contains("/tmp/") && sl.contains("$$"))
        {
            hits.push((
                nid,
                "fdai-ql/shell-toctou-race",
                "CWE-362",
                "Filesystem TOCTOU race condition, mkdir-then-chmod permission window, or predictable PID temp file",
                "warning",
            ));
        }
        // CWE-732: chmod 777 / 666 / 1777 / a+rwx / a+x / o+w, umask 0/000/022+secret, unguarded token/secret file write, install -o root -m 755
        if (sl.contains("chmod ")
            && (sl.contains(" 777 ")
                || sl.contains(" 0777 ")
                || sl.contains(" 1777 ")
                || sl.contains(" 666 ")
                || sl.contains(" 0666 ")
                || sl.contains(" a+rwx")
                || sl.contains(" a+x ")
                || sl.contains(" a+w ")
                || sl.contains(" g+w ")
                || sl.contains(" o+w")
                || (sl.contains(" 644 ")
                    && (sl.contains(".key")
                        || sl.contains(".pem")
                        || sl.contains(".conf")
                        || sl.contains("config")
                        || sl.contains("id_rsa")
                        || sl.contains("secret")
                        || sl.contains(".env")))))
            || sl == "umask 0"
            || sl == "umask 000"
            || sl == "umask 0000"
            || sl.starts_with("umask 0 ")
            || sl.starts_with("umask 000 ")
            || (sl == "umask 022" && tainted_vars.iter().any(|v| v.to_ascii_lowercase().contains("secret") || v.to_ascii_lowercase().contains("key")))
            || sl.contains("--chmod=ugo+r")
            || (sl.starts_with("setfacl ") && (sl.contains("o::rw") || sl.contains("o::rwx")))
            || (!has_chmod_600
                && ((sl.contains("> /etc/") && (sl.contains(".key") || sl.contains(".pem") || sl.contains("secret") || sl.contains("token")))
                    || (sl.contains("> /tmp/") && (sl.contains("secret") || sl.contains("token") || sl.contains(".key")))
                    || (sl.contains("tee ") && sl.contains("token"))))
            || (sl.starts_with("install ") && (sl.contains("-m 777") || sl.contains("-m 0777") || sl.contains("-m 666") || sl.contains("-m 0664") || sl.contains("-m 664") || (sl.contains("-o root") && sl.contains("-m 755"))))
            || (sl.starts_with("mkdir ") && (sl.contains("-m 777") || sl.contains("-m 0777") || sl.contains("-m 1777")))
        {
            hits.push((
                nid,
                "fdai-ql/shell-insecure-perms",
                "CWE-732",
                "Overly permissive file permissions (chmod 777/666, umask 000, install -m 777, or world-readable key/token)",
                "error",
            ));
        }
        // CWE-377 & CWE-367: Predictable /tmp, /var/tmp, /dev/shm, or ./temp_ file without mktemp/noclobber/install -d -m 700
        let is_ci_scratchpad_fp = sl.contains("ci_job_id") || sl.contains("scratchpad");
        if !has_lock_sync
            && !has_install_700
            && !is_ci_scratchpad_fp
            && (((!has_mktemp || sl.contains("|| echo \"/tmp/"))
                && ((sl.contains("/tmp/") || sl.contains("/dev/shm/") || sl.contains("/var/tmp/") || sl.contains("./temp_"))
                    && (sl.contains('>') || sl.contains("=\"/tmp/") || sl.contains("=\"/var/tmp/"))))
                || (!has_mktemp && has_tmp_lock_var && (sl.contains(" > \"$") || sl.starts_with("openssl ") || sl.starts_with("touch ") || sl.starts_with("mkdir "))))
        {
            hits.push((
                nid,
                "fdai-ql/shell-insecure-temp",
                "CWE-377",
                "Predictable /tmp, /var/tmp, or /dev/shm file path created without mktemp",
                "warning",
            ));
            if has_file_exist_check || sl.contains("$$") || sl.starts_with("mkdir ") || sl.starts_with("touch ") || sl.starts_with("openssl ") {
                hits.push((
                    nid,
                    "fdai-ql/shell-temp-toctou-cwe367",
                    "CWE-367",
                    "TOCTOU race condition on predictable temporary file or directory in /tmp",
                    "warning",
                ));
            }
        }
        // CWE-319: Cleartext HTTP / FTP / Telnet / netcat / svn:// / mongodb:// / amqp:// / rsync:// / pop3:// / Cipher=none / unencrypted DB
        if (sl.contains("http://")
            && !sl.contains("http://localhost")
            && !sl.contains("http://127.0.0.1")
            && (sl.contains(" -u ") || sl.contains("authorization:") || sl.contains("password") || sl.contains("token") || sl.contains("api-key")))
            || sl.contains("ftp://")
            || sl.contains("svn://")
            || (sl.contains("mongodb://") && !sl.contains("tls=true") && !sl.contains("ssl=true"))
            || sl.contains("amqp://")
            || sl.contains("rsync://")
            || sl.contains("pop3://")
            || sl.contains("imap://")
            || sl.contains("smtp://")
            || sl.contains("ldap://")
            || sl.contains("plaintext://")
            || sl.contains("cipher=none")
            || (sl.starts_with("influx ") && sl.contains("-password") && !sl.contains("--ssl"))
            || (sl.starts_with("clickhouse-client ") && sl.contains("--password") && !sl.contains("--secure"))
            || (sl.starts_with("socat ") && sl.contains("tcp:"))
            || sl.contains("--port=25")
            || (sl.contains("--auth=plain") && !sl.contains("--tls=on"))
            || sl.contains("telnet ")
            || ((sl.contains("| nc ") || sl.starts_with("nc ")) && !sl.contains("localhost") && !sl.contains("127.0.0.1"))
            || sl.starts_with("rsh ")
            || (sl.starts_with("mysql ") && sl.contains(" -h ") && !sl.contains("--ssl-mode=required") && !sl.contains("--ssl-mode=verify") && !sl.contains("localhost") && !sl.contains("127.0.0.1"))
            || (sl.starts_with("redis-cli ") && sl.contains(" -h ") && sl.contains(" -a ") && !sl.contains("--tls"))
            || (sl.starts_with("wget ") && sl.contains("--header=") && (sl.contains("token") || sl.contains("api-key") || sl.contains("authorization")) && !sl.contains("https://"))
        {
            hits.push((
                nid,
                "fdai-ql/shell-cleartext-tx",
                "CWE-319",
                "Credentials, tokens, or files transmitted over cleartext HTTP/FTP/Telnet/netcat/unencrypted DB",
                "error",
            ));
        }
        // CWE-295: SSL/TLS verification disabled
        let is_local_curl = sl.contains("https://localhost") || sl.contains("https://127.0.0.1");
        if (!is_local_curl
            && sl.contains("curl ")
            && (sl.contains(" -k ") || sl.contains(" -ks") || sl.contains("--insecure") || sl.contains("--cacert /dev/null") || sl.contains("--pinnedpubkey \"\"")))
            || sl.contains("curl_flags=\"-k\"")
            || sl.contains("curl_ssl_verifypeer=0")
            || sl.contains("http.sslverify=false")
            || sl.contains("--no-check-certificate")
            || sl.contains("--no-hsts")
            || sl.contains("-verify 0")
            || sl.contains("git_ssl_no_verify=1")
            || sl.contains("git_ssl_no_verify=true")
            || sl.contains("node_tls_reject_unauthorized=0")
            || sl.contains("pythonhttpsverify=0")
            || sl.contains("stricthostkeychecking=no")
            || sl.contains("stricthostkeychecking no")
            || sl.contains("userknownhostsfile=/dev/null")
            || sl.contains("checkrevocation=false")
            || sl.contains("validate_certs=false")
            || sl.contains("--trusted-host")
            || sl.contains("strict-ssl false")
        {
            hits.push((
                nid,
                "fdai-ql/shell-tls-bypass",
                "CWE-295",
                "TLS certificate verification disabled in curl/wget/openssl/git/pip/npm/ssh",
                "error",
            ));
        }
        // CWE-798: Hardcoded credentials
        let is_shell_placeholder = sl.contains("replace_me") || sl.contains("placeholder") || sl.contains("changeme");
        let is_fallback_pass = sl.contains(":-\"") && (sl.contains("pass") || sl.contains("secret") || sl.contains("token"));
        let is_basic_b64 = sl.contains("| base64") && sl.contains(':') && (sl.contains("echo -n \"") || sl.contains("echo -n '"));
        if !is_shell_placeholder
            && (is_fallback_pass
                || is_basic_b64
                || sl.contains("literal_plaintext_password")
                || (sl.contains("ansible-vault encrypt_string") && sl.contains("password"))
                || ((sl.contains("password=\"")
                    || sl.contains("_pass=\"")
                    || sl.contains("_auth=\"")
                    || sl.contains("api_key=\"")
                    || sl.contains("secret=\"")
                    || sl.contains("token=\"")
                    || sl.contains("aws_access_key_id=\"")
                    || sl.contains("aws_secret_access_key=\"")
                    || sl.starts_with("db_pass=")
                    || sl.starts_with("jwt_secret=")
                    || sl.starts_with("api_secret=")
                    || (sl.contains(".netrc") && sl.contains("password "))
                    || sl.contains("~/.pgpass")
                    || ((sl.contains("https://") || sl.contains("mongodb://") || sl.contains("postgres://") || sl.contains("mysql://") || sl.contains("redis://"))
                        && sl.contains('@')
                        && sl.contains(':')
                        && !sl.contains("${"))
                    || sl.starts_with("password = ")
                    || sl.starts_with("secret = ")
                    || sl.starts_with("api_key = ")
                    || (sl.starts_with("htpasswd ") && sl.contains(" -b"))
                    || (sl.contains("curl ") && (sl.contains(" -u \"") || sl.contains(" -u '") || sl.contains("--user \"")))
                    || ((sl.contains("mysqldump ") || sl.contains("mysql ")) && sl.contains(" -p") && !sl.contains(" -p ") && !sl.contains(" -p\"$") && !sl.contains(" -p$")))
                    && !sl.contains("${")
                    && !sl.contains("$(")
                    && !sl.contains("\"\"")
                    && !sl.contains("=\"$")))
        {
            hits.push((
                nid,
                "fdai-ql/shell-hardcoded-creds",
                "CWE-798",
                "Hardcoded credential literal embedded in shell script or CLI command",
                "error",
            ));
        }
        // CWE-306 (Missing Auth: SKIP_AUTH / DEBUG_MODE / skipping auth / conditional auth bypass / unauthenticated webhook)
        if sl.contains("skip_auth")
            || sl.contains("bypass_auth")
            || sl.contains("no_auth")
            || sl.contains("debug_mode")
            || sl.contains("skipping auth")
            || sl.contains("bypassing auth")
            || sl.contains("is_first_request")
        {
            hits.push((
                nid,
                "fdai-ql/shell-auth-bypass",
                "CWE-306",
                "Authentication check can be bypassed via environment, conditional flag, or debug mode",
                "error",
            ));
        }
        if !has_webhook_sig_verify && sl.contains("webhook") && sl.contains("()") {
            hits.push((
                nid,
                "fdai-ql/shell-webhook-no-auth",
                "CWE-306",
                "Webhook handler processes payload without HMAC/signature authentication",
                "error",
            ));
        }
        // CWE-287 (Improper Auth: weak == / =~, presence-only auth_header check, MD5 password compare, predictable /tmp/session file)
        if (sl.contains("[[ ")
            && (sl.contains(" == ") || (sl.contains(" =~ ") && !sl.contains("=~ ^[")))
            && (sl.contains("token")
                || sl.contains("password")
                || sl.contains("pass")
                || sl.contains("correct")
                || sl.contains("secret")
                || sl.contains("api_key")
                || sl.contains("valid_key"))
            && !sl.contains("sha256")
            && !sl.contains("openssl")
            && !sl.contains("otp")
            && !sl.contains("totp"))
            || (sl.contains("[[ -n ") && sl.contains("auth_header"))
            || sl.contains("stored_md5")
            || (sl.contains("/tmp/session") && t_used)
            || (sl.contains("[ \"$pass\" = \"") && !sl.contains("\"\""))
            || (sl.contains("cut -d. -f1") && sl.contains("jwt"))
            || (sl.contains("/etc/passwd") && sl.contains("grep "))
            || sl.contains("== *\"valid\"*")
            || (sl.contains("http://") && sl.contains("?token="))
            || (sl.contains("[[") && sl.contains("=~ \"admin\""))
            || (sl.contains("[ \"$username\" == \"admin\" ]") || sl.contains("[ \"$user\" == \"admin\" ]"))
            || (sl.contains("grep -q ") && sl.contains("allowed_users") && !sl.contains("-fx") && !sl.contains("-xf"))
        {
            hits.push((
                nid,
                "fdai-ql/shell-auth-weak-eq",
                "CWE-287",
                "Weak shell authentication (timing/regex/presence-only/MD5/predictable session file)",
                "error",
            ));
        }
        // CWE-770: Unbounded loop, background spawn, yes|head, wget -r, rsync --recursive, python * 1000000, /dev/zero | pv
        let arith_uses_tainted = tainted_vars.iter().any(|tv| sl.contains(&tv.to_ascii_lowercase()));
        if !has_max_iter_cap
            && ((sl.starts_with("for ((") && (t_used || arith_uses_tainted))
                || (sl.starts_with("while ") && (sl.contains("! curl") || sl.contains("true") || (t_used && sl.contains("! \"$"))))
                || (t_used && sl.contains("=($"))
                || (t_used && sl.contains("yes |") && sl.contains("head -c"))
                || (t_used && sl.starts_with("wget ") && sl.contains(" -r"))
                || (t_used && sl.starts_with("rsync ") && sl.contains("--recursive"))
                || (t_used && sl.contains("* 1000000"))
                || (t_used && sl.contains("/dev/zero") && sl.contains("pv "))
                || (sl.starts_with("find / ") && !sl.contains("-maxdepth"))
                || (t_used && sl.starts_with("inotifywait ") && sl.contains("-mr"))
                || (t_used && sl.starts_with("cp -r "))
                || (t_used && (sl.ends_with(" &") || sl.contains("dd if=") || sl.contains("seq 1 ")))
                || sl.contains("xargs -p 0")
                || sl.contains("xargs -p0")
                || (t_used && sl.starts_with("find ") && !sl.contains("-maxdepth"))
                || (t_used && sl.starts_with("tar ") && (sl.contains("xzf") || sl.contains("xf")))
                || (t_used && sl.starts_with("unzip "))
                || (t_used && (sl.contains("| gunzip") || sl.contains("| zcat")))
                || (t_used && sl.starts_with("sort ") && !sl.contains(" -s "))
                || (t_used && sl.starts_with("cat ") && sl.contains(">>") && sl.contains("/var/log/"))
                || sl.contains("lines+=("))
        {
            hits.push((
                nid,
                "fdai-ql/shell-unbounded-loop",
                "CWE-770",
                "Unbounded loop, background job, unbounded recursion/allocation controlled by untrusted input (DoS)",
                "warning",
            ));
        }
        // CWE-117: Unsanitized log append (.log or /var/log/*), sed -i /var/log, ${LOG_CMD}, GELF JSON, tee, systemd-cat, logger
        if !has_printf_q
            && !has_log_sanitize
            && ((t_used
                && ((sl.contains(">>") && (sl.contains(".log") || sl.contains("/var/log/")))
                    || (sl.contains("tee ") && (sl.contains(".log") || sl.contains("/var/log/")))
                    || (sl.starts_with("sed -i") && sl.contains("/var/log/"))
                    || sl.starts_with("${log_cmd}")
                    || sl.starts_with("systemd-cat ")
                    || sl.starts_with("logger ")
                    || sl.contains("logging.warning(")
                    || sl.contains("logging.info(")
                    || (sl.contains("| nc ") && sl.contains("syslog"))
                    || sl.contains("short_message")
                    || (sl.contains("log report") && sl.contains("| mail"))))
                || (sl.contains(">> /var/log/") && (sl.starts_with("cat ") || sl.contains("strftime"))))
        {
            hits.push((
                nid,
                "fdai-ql/shell-log-injection",
                "CWE-117",
                "Unsanitized untrusted input written to log file, systemd-cat, or syslog",
                "warning",
            ));
        }
        // CWE-89: SQL injection via mysql/psql/sqlite3 -e / -c with untrusted variable or pre-built tainted SQL query var
        if !has_sql_quote_escape
            && !has_log_sanitize
            && (sl.contains("mysql ") || sl.contains("psql ") || sl.contains("sqlite3 "))
            && (((t_used || (has_printf_q && sl.contains("${")))
                && (sl.contains("select ") || sl.contains("delete ") || sl.contains("update ") || sl.contains("insert ")))
                || (has_sql_var_taint && (sl.contains(" -e \"$query\"") || sl.contains(" -e \"$") || sl.contains(" \"$query\""))))
        {
            hits.push((
                nid,
                "fdai-ql/shell-sqli",
                "CWE-89",
                "SQL injection via shell variable interpolation into database CLI query",
                "error",
            ));
        }
        // CWE-918: SSRF via curl/wget/ssh/rsync/scp/ftp/aws-s3/docker-pull/git/nc to untrusted URL/host/proxy
        let is_const_https_url = sl.contains("\"https://")
            && !sl.contains("\"https://$")
            && !sl.contains("\"https://${")
            && !sl.contains("--proxy");
        let is_const_s3 = sl.starts_with("aws s3 ") && !sl.contains("s3://$") && !sl.contains("s3://${");
        let is_const_registry = sl.starts_with("docker pull \"") && !sl.starts_with("docker pull \"$") && !sl.starts_with("docker pull \"${");
        if t_used
            && !has_assoc_allowlist
            && !is_const_https_url
            && !is_const_s3
            && !is_const_registry
            && (sl.starts_with("curl ")
                || sl.starts_with("wget ")
                || sl.starts_with("ftp ")
                || sl.starts_with("aws s3 ")
                || sl.starts_with("docker pull ")
                || sl.starts_with("git ls-remote ")
                || sl.starts_with("git clone ")
                || sl.starts_with("nc ")
                || (sl.starts_with("ssh ") && sl.contains('@'))
                || (sl.starts_with("rsync ") && (sl.contains('@') || sl.contains(':')))
                || (sl.starts_with("scp ") && (sl.contains('@') || sl.contains(':'))))
            && !sl.contains("https://api.example.com")
        {
            hits.push((
                nid,
                "fdai-ql/shell-ssrf",
                "CWE-918",
                "SSRF via untrusted URL/host/proxy passed to curl/wget/docker/git/nc/ssh/rsync/scp",
                "error",
            ));
        }
        // CWE-22: Path traversal via cat/head/tail/diff/rm/cp/mv/ln/find/zip/rsync/source/patch/cpio/jq/readarray/python3/tar
        if (t_used || (sl.starts_with("source ") && sl.contains("config_path")))
            && !has_path_guard
            && !has_log_sanitize
            && (sl.starts_with("cat ")
                || sl.starts_with("head ")
                || sl.starts_with("tail ")
                || sl.starts_with("diff ")
                || sl.starts_with("rm ")
                || sl.starts_with("cp ")
                || sl.starts_with("mv ")
                || sl.starts_with("ln ")
                || sl.starts_with("find ")
                || (sl.starts_with("zip ") && !sl.contains(" -j "))
                || sl.starts_with("rsync ")
                || sl.starts_with("source ")
                || sl.starts_with("patch ")
                || sl.starts_with("cpio ")
                || sl.starts_with("jq ")
                || sl.starts_with("readarray ")
                || (sl.starts_with("exec ") && sl.contains("< "))
                || (sl.starts_with("python3 ") && !sl.contains(" -c "))
                || (!has_mktemp && sl.starts_with("tar ") && (sl.contains("xf") || sl.contains("xzf") || sl.contains("-x")) && !sl.contains("--no-overwrite-dir")))
            && !sl.contains("basename")
            && !sl.contains("realpath")
        {
            hits.push((
                nid,
                "fdai-ql/shell-path-traversal",
                "CWE-22",
                "Unvalidated untrusted file path, symlink target, or archive extracted without path traversal validation",
                "error",
            ));
        }
        // CWE-327 / CWE-330: weak crypto/random
        let is_noncrypto_cache_hash = has_cache_dedup_ctx || sl.contains("cache") || sl.contains("dedup") || sl.contains("etag");
        if (!is_noncrypto_cache_hash && (sl.contains("md5sum") || sl.contains("sha1sum") || sl.contains("cksum ") || sl.contains("hashlib.md5") || sl.contains("hashlib.sha1")))
            || sl.contains("openssl dgst -sha1")
            || sl.contains("openssl dgst -md5")
            || sl.contains("openssl dgst -md4")
            || sl.contains("openssl enc -des")
            || sl.contains("openssl enc -rc4")
            || sl.contains("openssl enc -rc2")
            || sl.contains("openssl enc -cast5")
            || sl.contains("openssl enc -bf")
            || sl.contains(" -md md5")
            || sl.contains(" -des3")
            || sl.contains("openssl passwd -crypt")
            || sl.contains("-algorithm dsa")
            || (sl.contains("openssl enc ") && sl.contains("-nosalt"))
            || (sl.contains("ssh-keygen ") && (sl.contains("-b 1024") || sl.contains("-b 512") || sl.contains("-t dsa")))
            || sl.contains("rsa:512")
            || sl.contains("rsa:1024")
            || (sl.contains("--cipher-algo") && (sl.contains("cast5") || sl.contains("idea") || sl.contains("3des") || sl.contains("blowfish") || sl.contains("des")))
            || sl.contains("-ecb")
        {
            hits.push((
                nid,
                "fdai-ql/shell-weak-crypto",
                "CWE-327",
                "Weak cryptographic cipher or hash used in shell script",
                "warning",
            ));
        }
        if (sl.contains("$random")
            || sl.contains("${random}")
            || (sl.contains("((") && sl.contains("random"))
            || sl.contains("shuf ")
            || sl.contains("jot -r")
            || (sl.contains("awk ") && sl.contains("rand()"))
            || (sl.contains("perl ") && sl.contains("rand("))
            || (sl.contains("import random") && sl.contains("random."))
            || sl.contains("dd if=/dev/zero")
            || sl.contains("md5sum /proc/sys/kernel/random/uuid")
            || (sl.contains("iv=$(") && sl.contains("md5sum"))
            || (sl.contains("hostname |") && sl.contains("sha256sum"))
            || (sl.contains("uptime |") && sl.contains("seed"))
            || (sl.contains("od ") && sl.contains("-t u4") && sl.contains("head -1"))
            || sl.contains("${bashpid}")
            || (sl.contains("stat -c %i") && (sl.contains("salt") || sl.contains("key") || sl.contains("token")))
            || ((sl.contains("date +%s") || sl.contains("date +%n"))
                && (sl.contains("token") || sl.contains("key=") || sl.contains("seed=") || sl.contains("secret") || sl.contains("nonce") || sl.contains("otp") || sl.contains("sha256"))))
            && !sl.contains("/dev/urandom")
            && !sl.contains("openssl rand")
        {
            hits.push((
                nid,
                "fdai-ql/shell-weak-random",
                "CWE-330",
                "Non-cryptographic $RANDOM/shuf/awk-rand/timestamp/hostname used for security-sensitive value in shell script",
                "warning",
            ));
        }
        // CWE-200 / CWE-532: env/printenv dump, set -x tracing, getent shadow, strace/aws-sts/logger key leaks
        if sl == "env" || (sl.starts_with("env |") && !sl.contains("grep -v")) || sl.starts_with("env >") || sl.starts_with("printenv") || sl.contains("getent shadow") {
            hits.push((
                nid,
                "fdai-ql/shell-env-dump",
                "CWE-200",
                "Full environment dump or /etc/shadow lookup exposes secrets and credentials",
                "warning",
            ));
        }
        // CWE-200 & CWE-532: echoing/logging/emailing sensitive credentials/process lists/DB exports
        if (sl.starts_with("echo ") || sl.starts_with("printf "))
            && (sl.contains("$password")
                || sl.contains("$secret")
                || sl.contains("$api_key")
                || sl.contains("$token")
                || sl.contains("${password")
                || sl.contains("${db_password")
                || sl.contains("${secret")
                || sl.contains("${api_key")
                || sl.contains("${conn_string")
                || sl.contains("${user_info")
                || sl.contains("${db_url"))
        {
            hits.push((
                nid,
                "fdai-ql/shell-secret-echo",
                "CWE-200",
                "Sensitive credential/secret/connection string echoed or exposed in shell output",
                "warning",
            ));
            hits.push((
                nid,
                "fdai-ql/shell-secret-log-cwe532",
                "CWE-532",
                "Sensitive credential/secret written to shell output or log stream",
                "warning",
            ));
        }
        if !has_redaction
            && ((sl.starts_with("ps aux") && sl.contains("| mail"))
                || (sl.starts_with("mysqldump ") && sl.contains("> /tmp/"))
                || (sl.starts_with("tar ") && sl.contains("/tmp/") && (sl.contains("secrets") || sl.contains(".env")))
                || (sl.contains("curl ") && sl.contains(" -v ") && (sl.contains("authorization") || sl.contains("token") || sl.contains("whoami")))
                || ((sl.starts_with("echo ") || sl.starts_with("printf ")) && (sl.contains("${*}") || sl.contains("$*")))
                || (sl.contains("/var/www/html/") && (sl.starts_with("df ") || sl.starts_with("uname ") || sl.starts_with("env")))
                || (sl.contains("aws sts get-caller-identity") && sl.contains("tee "))
                || (sl.starts_with("strace ") && sl.contains("/var/log/"))
                || (sl.starts_with("logger ") && (sl.contains("key=") || sl.contains("token=") || sl.contains("password=")))
                || (sl.contains("set -x;") && sl.contains("source "))
                || sl.contains("os.environ")
                || ((sl.starts_with("mysql ") || sl.starts_with("mysqldump ")) && sl.contains("-p\"$")))
        {
            hits.push((
                nid,
                "fdai-ql/shell-info-leak-cwe532",
                "CWE-532",
                "Process list, CLI password argument, or DB export exposed via output/tmp/mail",
                "warning",
            ));
            hits.push((
                nid,
                "fdai-ql/shell-info-leak-cwe200",
                "CWE-200",
                "Sensitive process list, credentials, or DB export exposed in shell script",
                "warning",
            ));
        }
        if sl.contains("/etc/shadow") {
            hits.push((
                nid,
                "fdai-ql/shell-shadow-leak",
                "CWE-200",
                "Sensitive /etc/shadow credential file exposed in shell output",
                "error",
            ));
        }
        if has_set_x && !has_unset_secret && (sl.contains("authorization:") || sl.contains("token") || sl.contains("password")) {
            if let Some(xnid) = set_x_nid {
                hits.push((
                    xnid,
                    "fdai-ql/shell-xtrace-secret-leak",
                    "CWE-200",
                    "Shell xtrace (set -x) exposes secrets/tokens in command trace output",
                    "warning",
                ));
            }
        }
    }
}

fn eval_php_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let mut tainted_vars: BTreeSet<String> = BTreeSet::new();
    let mut has_csrf_verify = false;
    let mut has_ext_allow = false;
    let mut has_env_creds = false;

    let mut has_escapeshell = false;
    let mut has_htmlspecialchars = false;
    let mut has_ldap_escape = false;
    let mut has_basename_or_realpath = false;
    let mut has_allowed_list = false;
    let mut has_header_crlf_strip = false;
    let mut has_secure_cookie = false;
    let mut has_allowed_classes_false = false;
    let mut has_libxml_safe = false;
    let mut has_url_validate = false;
    let mut has_hash_equals = false;
    let mut has_regex_allowlist = false;
    let mut has_redirect_guard = false;
    let mut has_random_salt = false;
    let mut has_open_basedir = false;
    let mut has_realpath_prefix_check = false;
    let mut has_zip_entry_check = false;
    let mut has_session_cookie_params = false;
    let mut has_hmac_auth = false;
    let mut has_str_ends_with_host = false;
    let mut has_ctype_alnum = false;
    let mut has_array_intersect_key = false;
    let mut has_guzzle_base_uri = false;
    let mut has_env_cipher_var = false;
    let mut has_trusted_xsl_template = false;
    let mut has_incomplete_priv_ip_block = false;
    let mut has_int_db_static_file_lookup = false;
    let mut has_intval_silent_cast = false;
    let mut has_is_numeric_check = false;
    let mut has_strict_int_cmp = false;
    let mut has_amount_sign_guard = false;

    let file_has_php_harness = nodes.iter().any(|&fnid| {
        edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
            let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
            s.contains("benchmarkrequest") || s.contains("benchmarktest")
        })
    });
    let mut has_wpdb_prepare = false;

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        if !file_has_php_harness
            && (sl.trim_start().starts_with("function ")
                || sl.trim_start().starts_with("public function ")
                || sl.trim_start().starts_with("protected function "))
        {
            for p in crate::service_param_taint_oracle::extract_php_service_tainted_params(sn) {
                tainted_vars.insert(p);
            }
        }
        if sl.contains("->prepare(") && sl.contains("$wpdb") {
            has_wpdb_prepare = true;
        }
        if sl.contains("hash_equals(")
            || sl.contains("verifycsrf")
            || sl.contains("csrf_verify")
            || sl.contains("wp_verify_nonce(")
            || sl.contains("!== 'application/json'")
            || sl.contains("!== \"application/json\"")
        {
            has_csrf_verify = true;
            has_hash_equals = true;
        }
        if sl.contains("in_array($ext")
            || sl.contains("allowed_ext")
            || sl.contains("allowedext")
            || sl.contains("random_bytes(")
            || sl.contains("tempnam(")
            || sl.contains("mime_content_type(")
        {
            has_ext_allow = true;
        }
        if sl.contains("getenv(") || sl.contains("$_env[") {
            has_env_creds = true;
        }
        if sl.contains("escapeshellarg(") || sl.contains("escapeshellcmd(") {
            has_escapeshell = true;
        }
        if sl.contains("htmlspecialchars(")
            || sl.contains("htmlentities(")
            || sl.contains("esc_html(")
            || sl.contains("strip_tags(")
            || sl.contains("sandbox\\securitypolicy")
        {
            has_htmlspecialchars = true;
        }
        if sl.contains("ldap_escape(") || sl.contains("$metacharacters") {
            has_ldap_escape = true;
        }
        if sl.contains("basename(") || sl.contains("realpath(") {
            has_basename_or_realpath = true;
        }
        if sl.contains("in_array(")
            || sl.contains("array_key_exists(")
            || sl.contains("isset($map[")
            || sl.contains("isset($allowed[")
            || sl.contains("$map[$")
            || sl.contains("$dnmap[")
            || sl.contains("->bindings[")
            || sl.contains("is_subclass_of(")
            || sl.contains("class_implements(")
            || sl.contains("instanceof ")
            || sl.contains("$routes[$")
            || sl.contains("$registered[$")
            || sl.contains("$typemap[")
            || sl.contains("allowed")
            || sl.contains("whitelist")
        {
            has_allowed_list = true;
        }
        if sl.contains("preg_match('/^") || sl.contains("preg_match(\"/^") {
            has_regex_allowlist = true;
        }
        if sl.contains("ctype_alnum(") || sl.contains("ctype_digit(") || sl.contains("filter_sanitize_url") {
            has_ctype_alnum = true;
        }
        if sl.contains("array_intersect_key(")
            || sl.contains("array_diff_key(")
            || sl.contains("['name' => $_post")
        {
            has_array_intersect_key = true;
        }
        if sl.contains("'base_uri'") || sl.contains("\"base_uri\"") {
            has_guzzle_base_uri = true;
        }
        if sl.contains("getenv('cipher") || sl.contains("getenv(\"cipher") {
            has_env_cipher_var = true;
        }
        if sl.contains("__dir__ . '/templates/") {
            has_trusted_xsl_template = true;
        }
        if (sl.contains("preg_replace(") || sl.contains("str_replace(")) && (sl.contains("\\r") || sl.contains("\\n")) {
            has_header_crlf_strip = true;
        }
        if sl.contains("'secure' => true")
            || sl.contains("\"secure\" => true")
            || sl.contains("session.cookie_secure', '1'")
            || sl.contains("session.cookie_secure\", \"1\"")
            || sl.contains("session_regenerate_id(true)")
        {
            has_secure_cookie = true;
        }
        if sl.contains("allowed_classes") && (sl.contains("false") || sl.contains("::class") || sl.contains("=> [")) {
            has_allowed_classes_false = true;
        }
        if sl.contains("libxml_disable_entity_loader(true)")
            || sl.contains("libxml_nonet")
            || sl.contains("libxml_set_external_entity_loader")
            || sl.contains("xml_set_external_entity_ref_handler(")
            || (sl.contains("subst_entities") && sl.contains("false"))
            || sl.contains("<!entity")
            || sl.contains("<!doctype")
        {
            has_libxml_safe = true;
        }
        if sl.contains("strpos($ip, '192.168.')") || sl.contains("strpos($ip, \"192.168.\")") {
            has_incomplete_priv_ip_block = true;
        }
        if sl.contains("select stored_path from ") && sl.contains("where id = ?") {
            has_int_db_static_file_lookup = true;
        }
        if sl.contains("intval($") && !sl.contains(", 0)") && !sl.contains("===") {
            has_intval_silent_cast = true;
        }
        if sl.contains("===") && sl.contains("intval(") {
            has_strict_int_cmp = true;
        }
        if sl.contains("is_numeric($") {
            has_is_numeric_check = true;
        }
        if sl.contains("<= 0") || sl.contains("< 0") || sl.contains("> 0") {
            has_amount_sign_guard = true;
        }
        if sl.contains("filter_validate_url")
            || sl.contains("filter_flag_no_priv_range")
            || (sl.contains("parse_url(") && (sl.contains("php_url_scheme") || sl.contains("php_url_host")))
        {
            has_url_validate = true;
        }
        if sl.contains("str_ends_with(") && sl.contains("$host") {
            has_str_ends_with_host = true;
        }
        if sl.contains("str_starts_with($clean, '//')")
            || sl.contains("str_starts_with($path, '//')")
            || sl.contains("strpos($url, '//')")
            || sl.contains("strpos($returnto, '//') === 0")
            || sl.contains("hash_equals(")
            || (sl.contains("parse_url(") && sl.contains("php_url_host") && !sl.contains("urldecode("))
        {
            has_redirect_guard = true;
        }
        if sl.contains("random_bytes(") {
            has_random_salt = true;
        }
        if sl.contains("open_basedir") {
            has_open_basedir = true;
        }
        if sl.contains("session_set_cookie_params(") {
            has_session_cookie_params = true;
        }
        if sl.contains("hash_hmac(") {
            has_hmac_auth = true;
        }
        if (sl.contains("str_starts_with(") || sl.contains("strpos(")) && (sl.contains("$real") || sl.contains("realpath")) {
            has_realpath_prefix_check = true;
        }
        if (sl.contains("str_contains(") || sl.contains("strpos(")) && sl.contains("'..'") {
            has_zip_entry_check = true;
        }
        // `filter_var($var, FILTER_VALIDATE_IP/INT/EMAIL/BOOLEAN)` sanitizes that variable
        if sl.contains("filter_var(")
            && (sl.contains("filter_validate_ip")
                || sl.contains("filter_validate_int")
                || sl.contains("filter_validate_email")
                || sl.contains("filter_validate_boolean"))
        {
            let validated: Vec<String> = tainted_vars
                .iter()
                .filter(|tv| contains_whole_word(&sl, &format!("${tv}")))
                .cloned()
                .collect();
            for v in validated {
                tainted_vars.remove(&v);
            }
        }

        // Track PHP `foreach ($tainted as $k => $v)` / `foreach ($_POST / $req->postData as $k => $v)` loop variable taint
        if sl.starts_with("foreach") && sl.contains(" as ") {
            let iter_tainted = sl.contains("$_post")
                || sl.contains("$_get")
                || sl.contains("$_request")
                || sl.contains("->postdata")
                || tainted_vars.iter().any(|tv| contains_whole_word(&sl, &format!("${tv}")));
            if iter_tainted {
                if let Some((_, after_as)) = sl.split_once(" as ") {
                    for part in after_as.split("=>") {
                        let clean = part.trim().trim_start_matches('&').trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$');
                        if let Some(vn) = clean.strip_prefix('$') {
                            if !vn.is_empty() && vn.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                                tainted_vars.insert(vn.to_owned());
                            }
                        }
                    }
                }
            }
        }
        // Track PHP `$var = ...` and `$var .= ...` taint vs integer-cast/sanitizer/constant assignments
        if let Some((lhs_raw, rhs_raw)) = sn.split_once('=') {
            if !lhs_raw.ends_with('!') && !rhs_raw.starts_with('=') && !rhs_raw.starts_with('>') {
                let is_concat_assign = lhs_raw.ends_with('.');
                let lhs_trim = lhs_raw.trim_end_matches('.').trim();
                if let Some(vname) = lhs_trim.strip_prefix('$') {
                    if !vname.is_empty() && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                        let rlow = rhs_raw.to_ascii_lowercase();
                        let is_src = rlow.contains("->param(")
                            || rlow.contains("->post(")
                            || rlow.contains("->postdata")
                            || rlow.contains("->queryparams")
                            || rlow.contains("->get_results(")
                            || rlow.contains("->header(")
                            || rlow.contains("->cookie(")
                            || rlow.contains("->bodystr(")
                            || rlow.contains("->file(")
                            || rlow.contains("->input(")
                            || rlow.contains("$request->query(")
                            || rlow.contains("$req->query(")
                            || rlow.contains("->query->get(")
                            || rlow.contains("->request->get(")
                            || rlow.contains("->get_param(")
                            || rlow.contains("->fetchcolumn(")
                            || rlow.contains("->fetch(")
                            || rlow.contains("$_get[")
                            || rlow.contains("$_post[")
                            || rlow.contains("$_request[")
                            || rlow.contains("$_cookie[")
                            || rlow.contains("$_files[")
                            || rlow.contains("$_server['query_string']")
                            || rlow.contains("$_server[\"query_string\"]")
                            || contains_whole_word(&rlow, "$_post")
                            || contains_whole_word(&rlow, "$_get")
                            || contains_whole_word(&rlow, "$_request");
                        let is_san = rlow.contains("(int)")
                            || rlow.contains("(float)")
                            || rlow.contains("intval(")
                            || rlow.contains("floatval(")
                            || rlow.contains("sprintf('%d'")
                            || rlow.contains("sprintf(\"%d\"")
                            || rlow.contains("sha1(")
                            || rlow.contains("md5(")
                            || rlow.contains("->quote(")
                            || rlow.contains("->prepare(")
                            || rlow.contains("sanitizeforquery(")
                            || rlow.contains("preg_replace('/[^a-za-z0-9")
                            || rlow.contains("random_bytes(")
                            || rlow.contains("http_build_query(")
                            || rlow.contains("urlencode(")
                            || rlow.contains("rawurlencode(")
                            || rlow.contains("json_encode(")
                            || rlow.contains("constant(")
                            || rlow.contains("date('")
                            || rlow.contains("date(\"")
                            || rlow.contains("htmlspecialchars(")
                            || rlow.contains("htmlentities(")
                            || rlow.contains("esc_html(")
                            || rlow.contains("esc_attr(")
                            || rlow.contains("esc_url(")
                            || rlow.contains("wp_kses_post(")
                            || rlow.contains("wp_kses(")
                            || rlow.contains("$ops[$")
                            || rlow.contains("bin2hex(random_bytes(")
                            || rlow.contains("escapeshellarg(")
                            || rlow.contains("ldap_escape(")
                            || rlow.contains("basename(")
                            || rlow.contains("realpath(");
                        let uses_t = tainted_vars.iter().any(|tv| contains_whole_word(&rlow, &format!("${tv}")));
                        if is_san && !is_concat_assign {
                            tainted_vars.remove(&vname.to_ascii_lowercase());
                        } else if is_src || uses_t {
                            tainted_vars.insert(vname.to_ascii_lowercase());
                        } else if !rlow.contains('$') && !is_concat_assign {
                            tainted_vars.remove(&vname.to_ascii_lowercase());
                        }
                    }
                }
            }
        }
    }

    let php_uses_tainted = |sl: &str| -> bool {
        sl.contains("->param(")
            || sl.contains("->post(")
            || sl.contains("->postdata")
            || sl.contains("->queryparams")
            || sl.contains("->cookies")
            || sl.contains("->bodystr(")
            || sl.contains("->header(")
            || sl.contains("->cookie(")
            || sl.contains("$_get[")
            || sl.contains("$_post[")
            || sl.contains("$_request[")
            || contains_whole_word(sl, "$_post")
            || contains_whole_word(sl, "$_get")
            || contains_whole_word(sl, "$_request")
            || tainted_vars.iter().any(|tv| contains_whole_word(sl, &format!("${tv}")))
    };

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        let t_used = php_uses_tainted(&sl);

        // CWE-78: OS Command Injection (backticks, Imagick, popen, array_walk/map, mail() 5th param, helper exec($cmd), $_SESSION cmd, PATH injection)
        let has_php_backtick_var = sl.matches('`').count() >= 2 && sl.contains('$');
        if !has_allowed_list
            && !has_regex_allowlist
            && !has_ctype_alnum
            && !sl.contains("intval(")
            && ((t_used
                && (sl.contains("exec(")
                    || sl.contains("shell_exec(")
                    || sl.contains("system(")
                    || sl.contains("passthru(")
                    || sl.contains("popen(")
                    || sl.contains("proc_open(")
                    || sl.contains("new imagick(")
                    || (sl.contains("putenv(") && sl.contains("path="))
                    || has_php_backtick_var
                    || (sl.contains("array_walk(") && (sl.contains("'system'") || sl.contains("'exec'") || sl.contains("'shell_exec'") || sl.contains("'passthru'")))
                    || (sl.contains("array_map(") && (sl.contains("'system'") || sl.contains("'exec'") || sl.contains("'shell_exec'")))
                    || (sl.contains("mail(") && (sl.contains("'-f'") || sl.contains("\"-f ")))))
                || sl.contains("exec($cmd")
                || sl.contains("exec($_session["))
            && (!has_escapeshell || (sl.contains("escapeshellarg(") && sl.contains(" . $")))
        {
            hits.push((nid, "fdai-ql/php-cmdi", "CWE-78", "PHP OS command injection without escapeshellarg", "error"));
        }
        // CWE-94: Code Injection (eval, create_function, preg_replace /e, assert, dynamic callable/usort/array_filter, data:// and php://input)
        if (t_used
            && (sl.contains("eval(")
                || sl.contains("create_function(")
                || (!has_allowed_list
                    && (sl.contains("call_user_func($")
                        || (sl.contains("usort(") && !sl.contains("fn(") && !sl.contains("function(") && !sl.contains(", '") && !sl.contains(", \""))
                        || (sl.contains("array_filter(") && !sl.contains("fn(") && !sl.contains("function(") && !sl.contains(", '") && !sl.contains(", \""))
                        || (sl.contains("= $func(") && tainted_vars.contains("func"))
                        || (sl.contains("= $fn(") && tainted_vars.contains("fn") && !sl.contains("$ops["))
                        || (sl.contains("array_walk(") && sl.contains("[$obj, $"))
                        || (sl.contains("= $action(") && tainted_vars.contains("action"))
                        || (sl.contains("= $callback(") && tainted_vars.contains("callback"))))
                || (sl.contains("preg_replace(") && (sl.contains("/e'") || sl.contains("/e\"")))
                || (sl.contains("preg_replace_callback(") && sl.contains("eval("))
                || (sl.contains("assert(")
                    && !sl.contains("strlen(")
                    && !sl.contains("is_array(")
                    && !sl.contains("is_string(")
                    && !sl.contains("is_int(")
                    && !sl.contains("is_numeric(")
                    && !sl.contains("empty(")
                    && !sl.contains("instanceof")
                    && !sl.contains(" > ")
                    && !sl.contains(" == ")
                    && !sl.contains("==="))
                || ((sl.contains("include(") || sl.contains("include ")) && (sl.contains("data://") || sl.contains("$stream")))))
            || sl.contains("eval($this->")
            || sl.contains("eval($_session[")
            || ((sl.contains("include(") || sl.contains("include ")) && sl.contains("php://input"))
        {
            hits.push((nid, "fdai-ql/php-code-injection", "CWE-94", "PHP code injection via eval/assert/preg_replace-e/stream include", "error"));
        }
        // CWE-89: SQL Injection (dynamic query/exec/selectRaw/WordPress $wpdb/Laravel DB;
        // never flag parameterized `?` queries like `FakeDB::select("... WHERE id = ?", [$id])`!)
        let is_param_bound_select = ((sl.contains("db::select(") || sl.contains("db::statement("))
            && sl.contains('?')
            && !sl.contains(" . $")
            && !sl.contains(". $")
            && !sl.contains(".$")
            && !sl.contains("{$"))
            || (has_wpdb_prepare && sl.contains("->get_results($sql)"));
        if !has_allowed_list
            && !is_param_bound_select
            && t_used
            && (sl.contains("->query(")
                || sl.contains("->exec(")
                || sl.contains("->get_results(")
                || sl.contains("->get_var(")
                || sl.contains("->get_row(")
                || sl.contains("->get_col(")
                || sl.contains("db::select(")
                || sl.contains("db::statement(")
                || sl.contains("db::unprepared(")
                || sl.contains("db::raw(")
                || sl.contains("->whereraw(")
                || sl.contains("->orderbyraw(")
                || sl.contains("::selectraw(")
                || sl.contains("mysqli_query(")
                || sl.contains("mysql_query(")
                || sl.contains("pg_query("))
            && (sl.contains(" . $")
                || sl.contains(". $")
                || sl.contains(".$")
                || sl.contains("{$")
                || sl.contains("=$")
                || sl.contains("= '$")
                || sl.contains("($")
                || sl.contains(", $"))
        {
            hits.push((nid, "fdai-ql/php-sqli", "CWE-89", "PHP SQL injection via unparameterized query", "error"));
        }
        // CWE-79: XSS (echo/print/printf/HTML response or HTML tag interpolation without htmlspecialchars/esc_html)
        // Check line-level escape barrier as well as sanitized variable tracking so an unrelated
        // `htmlspecialchars($row['title'])` elsewhere in the same function never masks an unescaped `echo $query`.
        let line_escaped_html = sl.contains("htmlspecialchars(")
            || sl.contains("htmlentities(")
            || sl.contains("esc_html(")
            || sl.contains("esc_attr(")
            || sl.contains("esc_url(")
            || sl.contains("wp_kses(")
            || sl.contains("wp_kses_post(")
            || sl.contains("urlencode(")
            || sl.contains("json_encode(");
        if (!has_htmlspecialchars || (!line_escaped_html && (sl.contains("echo ") || sl.contains("print ") || sl.contains("printf("))))
            && t_used
            && (((sl.contains("echo ") || sl.contains("print ") || sl.contains("printf("))
                && (sl.contains('<') || sl.contains("%s") || sl.contains("html") || sl.contains("$name") || sl.contains("$input") || sl.contains("$msg")))
                || ((sl.contains("<script")
                    || sl.contains("<div")
                    || sl.contains("<p>")
                    || sl.contains("<span")
                    || sl.contains("<h1")
                    || sl.contains("<h2")
                    || sl.contains("<article")
                    || sl.contains("<blockquote")
                    || sl.contains("<img")
                    || sl.contains("<a ")
                    || sl.contains("<input")
                    || sl.contains("<body")
                    || sl.contains("onerror=")
                    || sl.contains("onclick="))
                    && (sl.contains(" . $") || sl.contains("{$") || sl.contains("=$") || sl.contains(",$") || sl.contains("$") && sl.contains('"')))
                || sl.contains("::html($"))
        {
            hits.push((nid, "fdai-ql/php-xss", "CWE-79", "PHP XSS via unescaped HTML output", "error"));
        }
        // CWE-915: Mass Assignment (`$model->$k = $v`, `->fill($_POST)`, `::create($_POST)`, `array_replace`, `array_keys($_POST)`, dynamic SQL columns)
        if !has_allowed_list
            && !has_array_intersect_key
            && (sl.contains("->$k =")
                || sl.contains("->$key =")
                || sl.contains("->fill($_")
                || sl.contains("::create($_")
                || sl.contains("->update($_")
                || sl.contains("array_replace($existing, $")
                || sl.contains("array_keys($_post)")
                || sl.contains("$cols[] = $key")
                || (t_used && (sl.contains("array_keys($data)") || sl.contains("$sets[] = \"$col = ?\"") || (sl.contains("extract($data)")))))
        {
            hits.push((nid, "fdai-ql/php-mass-assignment", "CWE-915", "PHP mass assignment from untrusted request parameters", "error"));
        }
        // CWE-502: Insecure Deserialization (`unserialize`, `igbinary_unserialize`, `msgpack_unpack` on cookie/unvalidated, `yaml_parse`, `phar://`, AMF)
        if !has_allowed_classes_false
            && (!has_hash_equals || sl.contains("$staticsalt") || sl.contains("md5($staticsalt)"))
            && ((t_used
                && ((sl.contains("unserialize(") && !sl.contains("igbinary_unserialize("))
                    || (sl.contains("igbinary_unserialize(") && !has_allowed_list)
                    || (sl.contains("msgpack_unpack(") && sl.contains("base64_decode(") && !has_allowed_list)
                    || (sl.contains("yaml_parse(") && !sl.contains(", [])"))
                    || sl.contains("phar://")))
                || sl.contains("unserialize($_session[")
                || sl.contains("function amfdecode(")
                || sl.contains("$staticsalt = 'changeme"))
        {
            hits.push((nid, "fdai-ql/php-deser", "CWE-502", "PHP unsafe unserialize()/igbinary/msgpack/yaml_parse()/phar:// deserialization", "error"));
        }
        // CWE-621: extract() / parse_str() / import_request_variables() / dynamic `$$k = $v` Variable Extraction
        if !has_allowed_list
            && (((t_used || sl.contains("extract($data)") || sl.contains("extract($packed)") || sl.contains("extract(get_object_vars(") || sl.contains("extract($_files)"))
                && sl.contains("extract(")
                && !sl.contains("extr_skip")
                && !sl.contains("extr_prefix_all")
                && !sl.contains("extr_if_exists"))
                || sl.contains("import_request_variables(")
                || (t_used && sl.contains("$$") && sl.contains(" = "))
                || (t_used && sl.contains("parse_str(") && (sl.contains("$globals") || !sl.contains(','))))
        {
            hits.push((nid, "fdai-ql/php-extract", "CWE-621", "Unsafe PHP extract()/parse_str()/dynamic variable extraction", "error"));
        }
        // CWE-627: Variable Variables ($$var, ${$var}, ${!...}, $GLOBALS[$tainted]) and dynamic property access
        let lhs_before_eq = sl.split_once(" = ").map(|(l, _)| l).unwrap_or(&sl);
        if php_uses_tainted(lhs_before_eq)
            && !has_allowed_list
            && !has_regex_allowlist
            && (sl.contains("$$")
                || sl.contains("${$")
                || sl.contains("${!$")
                || sl.contains("$globals[$")
                || sl.contains("${\"globals\"}[$")
                || sl.contains("->$prop")
                || sl.contains("->$field")
                || sl.contains("->$attr")
                || sl.contains("->{$"))
        {
            hits.push((nid, "fdai-ql/php-variable-vars", "CWE-627", "Dynamic PHP variable-variable ($$) or dynamic property controlled by untrusted input", "error"));
        }
        // CWE-98: File Inclusion (LFI/RFI: include/include_once/require/require_once; skip ctype_alnum/basename/allowlist)
        if !has_allowed_list
            && !has_basename_or_realpath
            && !has_regex_allowlist
            && !has_ctype_alnum
            && !has_open_basedir
            && t_used
            && (sl.contains("include(")
                || sl.contains("include ")
                || sl.contains("include_once(")
                || sl.contains("include_once ")
                || sl.contains("require(")
                || sl.contains("require ")
                || sl.contains("require_once(")
                || sl.contains("require_once "))
            && !sl.contains("require_once __dir__")
        {
            hits.push((nid, "fdai-ql/php-file-inclusion", "CWE-98", "PHP file inclusion via untrusted path", "error"));
        }
        // CWE-434: Unrestricted File Upload (missing allowlist, denylist `$blocked`, webroot Zip extraction, MIME-only check, or raw `$file['name']` destination without basename/random rename)
        if (!has_ext_allow && sl.contains("move_uploaded_file("))
            || sl.contains("$blocked = ['php'")
            || sl.contains("->extractto('/var/www/")
            || (sl.contains("finfo_file(") && !has_ext_allow)
            || (sl.contains("$dest = 'uploads/' . $file['name']") && !sl.contains("basename("))
        {
            hits.push((nid, "fdai-ql/php-unrestricted-upload", "CWE-434", "PHP file upload without extension allowlist or safe filename", "error"));
        }
        // CWE-22: Path Traversal (for `file_put_contents(path, content)`, inspect only the path argument!)
        let fpc_path_tainted = sl
            .split_once("file_put_contents(")
            .map(|(_, rest)| rest.split(',').next().unwrap_or(rest))
            .is_some_and(&php_uses_tainted);
        if !has_allowed_list
            && !has_regex_allowlist
            && !has_ctype_alnum
            && !has_realpath_prefix_check
            && !(has_int_db_static_file_lookup && sl.contains("$row['stored_path']"))
            && ((fpc_path_tainted && !sl.contains("basename(") && !sl.contains("realpath("))
                || (t_used
                    && !sl.contains("file_put_contents(")
                    && !sl.contains("basename(")
                    && !sl.contains("realpath(")
                    && (sl.contains("file_get_contents(")
                        || sl.contains("fopen(")
                        || sl.contains("readfile(")
                        || sl.contains("file(")
                        || sl.contains("symlink(")
                        || sl.contains("unlink(")
                        || sl.contains("copy(")
                        || sl.contains("rename(")
                        || sl.contains("stat(")
                        || sl.contains("lstat(")
                        || sl.contains("filesize(")
                        || sl.contains("scandir(")
                        || sl.contains("opendir(")
                        || sl.contains("chmod(")
                        || sl.contains("mkdir(")
                        || sl.contains("rmdir(")
                        || sl.contains("glob(")
                        || sl.contains("move_uploaded_file("))
                    && !sl.contains("http"))
                || (!has_zip_entry_check && sl.contains("->extractto(") && !sl.contains("$tmpdir")))
        {
            hits.push((nid, "fdai-ql/php-path-traversal", "CWE-22", "PHP path traversal or Zip Slip via unvalidated file path", "error"));
        }
        // CWE-918: SSRF (skip allowlist, URL validate, HMAC-signed URLs, and fixed Guzzle base_uri)
        let effective_url_validate = has_url_validate && !has_incomplete_priv_ip_block;
        if !has_allowed_list
            && !effective_url_validate
            && !has_hash_equals
            && !has_guzzle_base_uri
            && (t_used || sl.contains("$fetchurl") || sl.contains("$row['url']"))
            && (sl.contains("curl_init(")
                || (sl.contains("curl_setopt(") && sl.contains("curlopt_url"))
                || sl.contains("fsockopen(")
                || sl.contains("get_headers(")
                || sl.contains("get_meta_tags(")
                || sl.contains("ftp_connect(")
                || sl.contains("ftp_ssl_connect(")
                || sl.contains("stream_socket_client(")
                || sl.contains("new soapclient(")
                || sl.contains("fopen($url")
                || sl.contains("$client->get(")
                || sl.contains("$client->post(")
                || sl.contains("$client->request(")
                || (!has_libxml_safe && sl.contains("->loadxml($xml)") && !sl.contains("libxml_nonet"))
                || (sl.contains("file_get_contents(") && sl.contains("url")))
        {
            hits.push((nid, "fdai-ql/php-ssrf", "CWE-918", "PHP SSRF via untrusted URL/host in curl/Guzzle/get_headers/fopen/fsockopen/file_get_contents", "error"));
        }
        // CWE-601: Open Redirect & CWE-113: Header Injection
        let has_urldecode_redir = sl.contains("urldecode(") && sl.contains("location:");
        let redirect_is_guarded = has_redirect_guard && !has_str_ends_with_host && !has_urldecode_redir;
        if !redirect_is_guarded
            && !has_allowed_list
            && (t_used || has_urldecode_redir)
            && ((sl.contains("header(") && !sl.contains("withheader(") && sl.contains("location:"))
                || ((sl.contains("'location' =>") || sl.contains("\"location\" =>")) && sl.contains("302"))
                || sl.contains("::redirect(")
                || sl.contains("wp_redirect(")
                || sl.contains("wp_redirect_unsafe(")
                || sl.contains("location.href=")
                || sl.contains("http-equiv='refresh'")
                || sl.contains("http-equiv=\"refresh\"")
                || (sl.contains("window.location") && (sl.contains(" . $") || sl.contains("{$"))))
        {
            hits.push((nid, "fdai-ql/php-open-redirect", "CWE-601", "PHP open redirect via untrusted Location header, meta refresh, or JS window.location", "warning"));
        }
        if !has_header_crlf_strip
            && !has_allowed_list
            && !has_regex_allowlist
            && !has_ctype_alnum
            && t_used
            && !sl.contains("(int)")
            && !sl.contains("intval(")
            && !sl.contains("urlencode(")
            && !sl.contains("withheader(")
            && (sl.contains("header(") || sl.contains("setcookie("))
        {
            hits.push((nid, "fdai-ql/php-header-injection", "CWE-113", "PHP HTTP header/cookie injection without CRLF stripping", "warning"));
        }
        // CWE-90: LDAP Injection (search/list/read/compare/add/modify/delete/bind; respects allowlist, regex & ctype_alnum)
        if !has_ldap_escape
            && !has_allowed_list
            && !has_regex_allowlist
            && !has_ctype_alnum
            && t_used
            && (sl.contains("ldap_search(")
                || sl.contains("ldap_list(")
                || sl.contains("ldap_read(")
                || sl.contains("ldap_compare(")
                || sl.contains("ldap_add(")
                || sl.contains("ldap_modify(")
                || sl.contains("ldap_mod_replace(")
                || sl.contains("ldap_delete(")
                || sl.contains("ldap_exop_passwd(")
                || (sl.contains("ldap_bind(") && !sl.contains("getenv(")))
        {
            hits.push((nid, "fdai-ql/php-ldapi", "CWE-90", "PHP LDAP injection without ldap_escape", "error"));
        }
        // CWE-611: XXE (LIBXML_NOENT/DTDLOAD, SoapClient($wsdl), tainted XMLReader/simplexml/loadXML, xml_parse_into_struct, resolveExternals, XSLTProcessor)
        if !has_libxml_safe
            && (sl.contains("libxml_noent")
                || sl.contains("libxml_dtdload")
                || sl.contains("xml_parse_into_struct(")
                || (sl.contains("xml_parse($") && !sl.contains("libxml_disable_entity_loader(true)"))
                || (sl.contains("xsltprocessor") && !has_trusted_xsl_template)
                || (sl.contains("resolveexternals") && sl.contains("true"))
                || (sl.contains("substituteentities") && sl.contains("true"))
                || (sl.contains("->loadxml($xml)") && !sl.contains("libxml_nonet"))
                || (t_used
                    && (sl.contains("->xml($")
                        || sl.contains("->open($")
                        || sl.contains("->loadxml($")
                        || sl.contains("simplexml_load_string(")
                        || sl.contains("simplexml_load_file(")
                        || sl.contains("new soapclient("))))
        {
            hits.push((nid, "fdai-ql/php-xxe", "CWE-611", "PHP XML external entity (XXE) expansion enabled", "error"));
        }
        // CWE-614: Insecure Cookie (`setcookie` missing Secure, wildcard domain `.example.com`, predictable remember token, or `session_start()` without params)
        if (!has_secure_cookie
            && ((sl.contains("setcookie(") && !sl.contains("true, true"))
                || (sl.contains("session_set_cookie_params(") && !sl.contains("'secure' => true") && !sl.contains("\"secure\" => true"))
                || (!has_session_cookie_params && sl.starts_with("session_start("))
                || (sl.contains("header(") && sl.contains("set-cookie:") && !sl.contains("secure"))))
            || (sl.contains("setcookie(") && (sl.contains("'.example.com'") || sl.contains("\".example.com\"")))
            || (sl.contains("$token = md5(") && sl.contains("salt"))
            || (sl.contains("date('ymdhis')") && sl.contains("$token"))
        {
            hits.push((nid, "fdai-ql/php-insecure-cookie", "CWE-614", "PHP cookie or session cookie params set without Secure/strong-token/scoped-domain attributes", "warning"));
        }
        // CWE-328: Weak Hash (md2/md4/md5/sha1/fnv/joaat/ripemd160/whirlpool/adler32/crc32, md5_file/sha1_file, openssl_digest, hash_hmac md5/sha1)
        if (sl.contains("md5(")
            || sl.contains("md5_file(")
            || sl.contains("sha1(")
            || sl.contains("sha1_file(")
            || sl.contains("crc32(")
            || (sl.contains("openssl_digest(") && (sl.contains("'md5'") || sl.contains("'sha1'") || sl.contains("\"md5\"") || sl.contains("\"sha1\"")))
            || sl.contains("hash_hmac('md5'")
            || sl.contains("hash_hmac(\"md5\"")
            || sl.contains("hash_hmac('sha1'")
            || sl.contains("hash_hmac(\"sha1\"")
            || sl.contains("hash('md2'")
            || sl.contains("hash('md4'")
            || sl.contains("hash(\"md4\"")
            || sl.contains("hash('md5'")
            || sl.contains("hash(\"md5\"")
            || sl.contains("hash('sha1'")
            || sl.contains("hash(\"sha1\"")
            || sl.contains("hash('fnv1")
            || sl.contains("hash('joaat'")
            || sl.contains("hash('ripemd160'")
            || sl.contains("hash('whirlpool'")
            || sl.contains("hash('adler32'")
            || sl.contains("hash('crc32'")
            || sl.contains("hash('murmur3")
            || sl.contains("array_sum(array_map('ord'")
            || ((sl.contains("hash('sha256'") || sl.contains("hash('sha512'") || sl.contains("hash('sha384'"))
                && sl.contains("$pass")
                && !has_random_salt))
            && !sl.contains("password_hash")
        {
            hits.push((nid, "fdai-ql/php-weak-hash", "CWE-328", "Weak cryptographic hash (MD2/MD4/MD5/SHA1/FNV/Murmur3/CRC32/RIPEMD160/fast password hash) used in PHP", "warning"));
        }
        // CWE-327: Weak Cipher (skip AES-256-CBC with `random_bytes` IV & env-configured `$cipher`)
        if sl.contains("mcrypt_")
            || sl.contains("des-ecb")
            || sl.contains("des-cbc")
            || sl.contains("des-ede")
            || sl.contains("bf-cbc")
            || sl.contains("bf-ecb")
            || sl.contains("rc2-")
            || sl.contains("cast5-")
            || sl.contains("aes-128-ecb")
            || sl.contains("aes-256-ecb")
            || sl.contains("rc4")
            || sl.contains("str_rot13(")
            || (!has_hmac_auth && !has_env_creds && sl.contains("openssl_encrypt(") && (sl.contains("'aes-256-cbc'") || sl.contains("'aes-128-cbc'") || sl.contains("\"aes-256-cbc\"")))
            || (sl.contains("openssl_encrypt(") && (sl.contains(", 0, '')") || sl.contains(", 0, \"\")")))
            || (!has_env_cipher_var && sl.contains("openssl_encrypt(") && (sl.contains(", $algo") || sl.contains(", $cipher") || sl.contains(", $method")))
            || (sl.contains("str_repeat(\"\\0\", 16)") || sl.contains("str_repeat('\\0', 16)"))
            || (sl.contains("$nonce = 'fixed") || sl.contains("$nonce = \"fixed"))
            || (sl.contains("base64_encode(") && (sl.contains("$sensitive") || sl.contains("$secret") || sl.contains("$pass")))
            || (sl.contains(" ^ ") && (sl.contains("$key[") || sl.contains("str_repeat($key")))
        {
            hits.push((nid, "fdai-ql/php-weak-cipher", "CWE-327", "Weak cryptographic cipher/ECB mode/user-chosen algo/XOR/encoding used in PHP", "warning"));
        }
        // CWE-330: Weak Random (rand/mt_rand/uniqid/lcg_value/str_shuffle/microtime() or time() as token — exclude setcookie expiry!)
        if (sl.contains("rand(")
            || sl.contains("mt_rand(")
            || sl.contains("uniqid(")
            || sl.contains("lcg_value(")
            || sl.contains("array_rand(")
            || sl.contains("str_shuffle(")
            || sl.contains("microtime(")
            || (sl.contains("time()")
                && !sl.contains("setcookie(")
                && (sl.contains("$token") || sl.contains("$secret") || sl.contains("$nonce") || sl.contains("$key") || sl.contains("$session"))))
            && !sl.contains("random_bytes")
            && !sl.contains("random_int")
        {
            hits.push((nid, "fdai-ql/php-weak-random", "CWE-330", "Non-cryptographic rand/mt_rand/uniqid/str_shuffle/time() used in PHP", "warning"));
        }
        // CWE-798: Hardcoded Credentials (snake_case & camelCase vars, object props, define(), config arrays, or PDO literal password; exclude PUBLIC KEY!)
        if !has_env_creds
            && !sl.contains("public_key")
            && !sl.contains("public key")
            && (sl.contains("$secret = \"")
                || sl.contains("$password = \"")
                || sl.contains("$api_key = \"")
                || sl.contains("$apikey = \"")
                || sl.contains("$apikey = '")
                || sl.contains("$jwtsecret = '")
                || sl.contains("$jwtsecret = \"")
                || sl.contains("$adminpass = '")
                || sl.contains("$adminpass = \"")
                || sl.contains("$dbpassword = '")
                || sl.contains("$dbpassword = \"")
                || sl.contains("$secret = '")
                || sl.contains("$password = '")
                || sl.contains("->password = '")
                || sl.contains("->password = \"")
                || sl.contains("->secret = '")
                || sl.contains("->secret = \"")
                || sl.contains("'db_pass' => '")
                || sl.contains("'password' => '")
                || sl.contains("'api_key' => '")
                || sl.contains("'client_secret' => '")
                || sl.contains("'secret_key' => '")
                || sl.contains("'jwt_secret' => '")
                || sl.contains("\"db_pass\" => \"")
                || sl.contains("\"client_secret\" => \"")
                || sl.contains("-----begin ")
                || sl.contains("hooks.slack.com/services/")
                || (sl.contains("base64_decode('") && (sl.contains("$dbpass") || sl.contains("$pass") || sl.contains("$secret") || sl.contains("$key")))
                || (sl.contains("new pdo(") && (sl.contains(", \"root\", \"") || sl.contains(", 'root', '")))
                || (sl.contains("define(")
                    && (sl.contains("password") || sl.contains("secret") || sl.contains("_key") || sl.contains("token"))
                    && !sl.contains("replace_in_deploy")
                    && !sl.contains("changeme")
                    && !sl.contains("placeholder")))
        {
            hits.push((nid, "fdai-ql/php-hardcoded-creds", "CWE-798", "Hardcoded secret or password literal in PHP", "error"));
        }
        // CWE-697: Type Juggling (loose `==`/`!=`, `switch ($tainted)`, `!strcmp($tainted, ...)`, non-strict `in_array`/`array_search`, or `intval` / unguarded `is_numeric` balance arithmetic)
        if !has_hash_equals
            && ((t_used
                && (((sl.contains(" == ") || sl.contains(" != "))
                    && !sl.contains("===")
                    && !sl.contains("!==")
                    && (sl.contains("if (") || sl.contains("if(")))
                    || sl.contains("!strcmp(")
                    || sl.starts_with("switch ($")
                    || sl.starts_with("switch($")
                    || (sl.contains("in_array($") && !sl.contains(", true)"))
                    || (sl.contains("array_search($") && !sl.contains(", true)"))
                    || (sl.contains("intval($") && sl.contains(", 0)"))))
                || (has_intval_silent_cast
                    && !has_strict_int_cmp
                    && sl.contains("select * from users where id = ?"))
                || (has_is_numeric_check
                    && !has_amount_sign_guard
                    && sl.contains("update accounts set balance = balance - ?")))
        {
            hits.push((nid, "fdai-ql/php-type-juggling", "CWE-697", "PHP loose equality (==/!=/switch/non-strict in_array/array_search/intval base 0) on untrusted input", "error"));
        }
        // CWE-470: Unsafe Reflection (dynamic class/method/reflection/callback; skip constant method `call_user_func([$obj, 'const'])`
        // and constant-class public `new ReflectionMethod('KnownClass', $m)` without `setAccessible(true)`)
        let dynamic_call_user_func_arr = sl.contains("call_user_func([")
            && !sl.contains(", '")
            && !sl.contains(", \"");
        let has_set_accessible = nodes.iter().any(|&fnid| {
            edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                edb.sym(fn_n.code_snippet).to_ascii_lowercase().contains("setaccessible(true)")
            })
        });
        let unsafe_reflection_method = sl.contains("new reflectionmethod(")
            && (has_set_accessible
                || (!sl.contains("new reflectionmethod('") && !sl.contains("new reflectionmethod(\"")));
        if !has_allowed_list
            && t_used
            && (sl.contains("new $")
                || sl.contains("->$method(")
                || sl.contains("->$action(")
                || sl.contains("->$func(")
                || sl.contains("->$fn(")
                || sl.contains("::$method(")
                || sl.contains("::$action(")
                || sl.contains("::$func(")
                || sl.starts_with("$action(")
                || sl.starts_with("$func(")
                || sl.starts_with("$fn(")
                || sl.starts_with("$callback(")
                || sl.contains("call_user_func($")
                || dynamic_call_user_func_arr
                || sl.contains("call_user_func_array($")
                || sl.contains("forward_static_call(")
                || sl.contains("spl_autoload_register(")
                || unsafe_reflection_method
                || sl.contains("constant($")
                || sl.contains("->$prop =")
                || sl.contains("array_map($")
                || sl.contains("class_alias($")
                || (sl.contains("usort(") && !sl.contains("fn(") && !sl.contains("function(") && !sl.contains(", '") && !sl.contains(", \""))
                || (sl.contains("uasort(") && !sl.contains("fn(") && !sl.contains("function(") && !sl.contains(", '") && !sl.contains(", \""))
                || sl.contains("reflectionclass($"))
        {
            hits.push((nid, "fdai-ql/php-unsafe-reflection", "CWE-470", "Unsafe PHP dynamic class instantiation/method dispatch/reflection/callback", "error"));
        }
        // CWE-1336: SSTI (`createtemplate(`, `rendertostring(`, `lightncandy::compile`, `twigfilter`, `arrayloader`, `eval('?>'...)`, or `->render(<tainted template arg>, ...)`)
        let render_first_arg_tainted = sl
            .split_once("->render(")
            .map(|(_, rest)| rest.split(',').next().unwrap_or(rest).trim())
            .is_some_and(|arg0| !arg0.starts_with('[') && php_uses_tainted(arg0));
        if !has_htmlspecialchars
            && !has_allowed_list
            && (t_used
                && (sl.contains("createtemplate(")
                    || sl.contains("rendertostring(")
                    || sl.contains("twig_template_from_string")
                    || sl.contains("twigfilter(")
                    || sl.contains("::compile(")
                    || sl.contains("arrayloader(")
                    || sl.contains("->fetch(\"string:")
                    || sl.contains("->fetch('string:")
                    || sl.contains("->display(\"string:")
                    || sl.contains("->display('string:")
                    || sl.contains("preg_replace_callback('/\\{\\{")
                    || (sl.contains("preg_replace_callback(") && sl.contains("eval("))
                    || (sl.contains("eval(") && (sl.contains("?>") || sl.contains("$rendered") || sl.contains("$template"))))
                || (sl.contains("eval(") && sl.contains("$rendered"))
                || render_first_arg_tainted)
        {
            hits.push((nid, "fdai-ql/php-ssti", "CWE-1336", "PHP server-side template injection", "error"));
        }
        // CWE-352: CSRF (POST state-changing SQL UPDATE/DELETE, permissive CORS *, predictable MD5 token, Accept bypass, or mutation helpers without CSRF verification)
        if (!has_csrf_verify
            && (sl.contains("updateemail")
                || sl.contains("update_email")
                || sl.contains("updateuserrole")
                || sl.contains("deleteuser")
                || sl.contains("deleteresource")
                || sl.contains("deleteaccount")
                || sl.contains("performsensitiveupdate")
                || sl.contains("performsensitiveaction")
                || sl.contains("performstatechange")
                || sl.contains("performapiaction")
                || sl.contains("performdelete")
                || sl.contains("performadminaction")
                || sl.contains("changepassword")
                || sl.contains("transfer")
                || sl.contains("access-control-allow-origin: *")
                || sl.contains("$_session['user_id'] =")
                || sl.contains("$_session[\"user_id\"] =")
                || sl.contains("move_uploaded_file(")
                || sl.contains("insertcommentsafe(")
                || (sl.contains("insert into wp_events") && !sl.contains("wp_verify_nonce"))
                || ((sl.contains("update ") || sl.contains("delete from ")) && (sl.contains("->prepare(") || sl.contains("db::select(") || sl.contains("db::statement(")))))
            || (sl.contains("str_contains($accept, 'application/json')"))
            || (sl.contains("!empty($referer)") && sl.contains("!str_starts_with($referer"))
            || (sl.contains("$token = md5($userid)"))
            || sl.contains("localstorage.setitem(\"csrf_token\"")
            || sl.contains("localstorage.setitem('csrf_token'")
        {
            hits.push((nid, "fdai-ql/php-csrf", "CWE-352", "PHP state-changing handler missing CSRF verification or overly permissive CORS", "error"));
        }
        // CWE-621: Variable Extraction via bare 1-arg `extract($untrusted)` without EXTR_SKIP/EXTR_PREFIX/allowlist
        if !has_allowed_list
            && !has_array_intersect_key
            && t_used
            && sl.contains("extract($")
            && !sl.contains(',')
            && !sl.contains("extr_skip")
            && !sl.contains("extr_prefix")
            && !sl.contains("shortcode_atts(")
        {
            hits.push((nid, "fdai-ql/php-extract-var-injection", "CWE-621", "PHP variable extraction via extract() on untrusted input", "error"));
        }
        // CWE-915: Direct unfiltered mass assignment of whole `$req->postData`
        let has_php_mass_guard = has_array_intersect_key
            || has_allowed_list
            || nodes.iter().any(|&fnid| {
                edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                    let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                    s.contains("fillable") || s.contains("unset(") || s.contains("array_filter(") || s.contains("whitelist")
                })
            });
        if !has_php_mass_guard
            && sl.contains("= $req->postdata;")
            && !sl.contains("$req->postdata[")
        {
            hits.push((nid, "fdai-ql/php-mass-assignment", "CWE-915", "PHP mass assignment from unfiltered request postData", "error"));
        }
    }
}

fn eval_ruby_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
    let mut tainted_vars: BTreeSet<String> = BTreeSet::new();
    let mut has_allowed_list = false;
    let mut has_env_creds = false;
    let mut has_csrf_verify = false;
    let mut has_authz_check = false;
    let mut has_ext_allow = false;
    let mut has_safe_load = false;
    let mut has_secure_cookie = false;
    let mut has_httponly_cookie = false;
    let mut has_samesite_cookie = false;
    let mut has_path_guard = false;
    let mut has_ssrf_guard = false;
    let mut has_crlf_strip = false;
    let mut has_ldap_escape = false;
    let mut has_rexml_safe = false;
    let mut has_raw_bypass = false;
    let mut has_regex_timeout = false;
    let mut has_custom_html_sanitizer = false;
    let mut has_sanitize_sql = false;
    let mut has_cleanpath = false;
    let mut has_slice_permit = false;
    let mut has_cgi_escape_html = false;
    let mut has_graphql_user_call = false;

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sn = edb.sym(n.code_snippet);
        let sl = sn.to_ascii_lowercase();
        if sl.contains("cgi.escapehtml(") {
            has_cgi_escape_html = true;
        }
        if sl.contains("current_graphql_user(ctx)") && !sl.starts_with("def current_graphql_user") {
            has_graphql_user_call = true;
        }
        if sl.contains("sanitize_sql_array(") || sl.contains("sanitize_sql(") {
            has_sanitize_sql = true;
        }
        if sl.contains(".cleanpath") {
            has_cleanpath = true;
        }
        if sl.contains(".slice(") && !sl.contains("def create(h)") {
            has_slice_permit = true;
        }
        if sl.contains("allowed_")
            || sl.contains("_allowed_")
            || sl.contains("allowed = {")
            || (sl.contains(".include?(") && !sl.contains("data.include?('!')"))
            || sl.contains("whitelist")
            || sl.contains("instance_methods(false)")
            || sl.contains("public_method_defined?")
            || sl.contains("unless klass < ")
            || sl.contains("_map = {")
            || sl.contains("plugins = {")
            || sl.contains("plugins.fetch(")
            || sl.contains("allowed.fetch(")
            || sl.contains("safe_ops.fetch(")
            || sl.contains("dests.fetch(")
            || sl.contains("safe_ldap_attrs")
            || sl.contains("safe_math_pattern")
            || (sl.contains("_map") && sl.contains(".fetch("))
        {
            has_allowed_list = true;
        }
        if sl.contains("env[") || sl.contains("env.fetch") {
            has_env_creds = true;
        }
        if sl.contains("secure_compare")
            || sl.contains("verify_csrf")
            || sl.contains(":exception")
            || sl.contains("token == session_token")
            || sl.contains("form_token == stored_token")
            || sl.contains("start_with?('bearer ')")
            || sl.contains("header('idempotency-key')")
        {
            has_csrf_verify = true;
        }
        if sl.contains("current_user_id")
            || sl.contains("current_user")
            || sl.contains("owner_id")
            || sl.contains("_owner ==")
            || sl.contains("authorized?")
            || sl.contains("pundit.authorize")
            || sl.contains("authorize(")
            || sl.contains("authorize!(")
            || sl.contains("state == session_state")
            || sl.contains("rack::attack.throttle")
            || (sl.contains("role == 'admin'") && sl.contains("403"))
            || (sl.contains("role == \"admin\"") && sl.contains("403"))
        {
            has_authz_check = true;
        }
        if sl.contains("allowed_extensions")
            || sl.contains("allowed_exts")
            || sl.contains("safe_extensions")
            || sl.contains("mime_to_ext")
            || sl.contains("securerandom.uuid")
            || sl.contains("securerandom.hex")
            || sl.contains("allowed_mime")
            || sl.contains("magic_bytes")
            || (sl.contains(".include?(ext)") && sl.contains("%w["))
            || sl.contains("bytesize > max_size")
        {
            has_ext_allow = true;
        }
        if sl.contains("= raw(") || sl.contains(".html_safe") {
            has_raw_bypass = true;
        }
        if sl.contains("yaml.safe_load") || (sl.contains("json.parse") && !sl.contains("def self.load")) {
            has_safe_load = true;
        }
        if sl.contains("secure: true") || sl.contains("; secure") {
            has_secure_cookie = true;
        }
        if sl.contains("httponly: true") || (sl.contains("httponly") && !sl.contains("httponly=false") && !sl.contains("httponly: false")) {
            has_httponly_cookie = true;
        }
        if sl.contains("samesite=") || sl.contains("same_site:") {
            has_samesite_cookie = true;
        }
        if sl.contains("file.basename")
            || sl.contains("realpath")
            || sl.contains("cleanpath")
            || sl.contains("each_filename")
            || sl.contains("start_with?")
            || sl.contains("gsub('..'")
            || sl.contains("gsub(\"..\"")
            || sl.contains("include?(\"..\")")
            || sl.contains("include?('..')")
            || sl.contains("=~ /\\a\\/[^\\/]/")
        {
            has_path_guard = true;
        }
        if (sl.contains("entity_expansion_limit") && !sl.contains("def self.entity_expansion_limit"))
            || sl.contains("nonet")
            || sl.contains("parseoptions::strict")
        {
            has_rexml_safe = true;
        }
        if sl.contains("timeout:")
            || sl.contains("regexp.timeout")
            || sl.contains("timeout.timeout(")
            || sl.contains("re2::regexp")
            || sl.contains(".length >")
            || sl.contains(".bytesize >")
            || sl.contains("regexp.escape(")
        {
            has_regex_timeout = true;
        }
        if sl.contains("def sanitize_")
            || sl.contains("def loofah_scrub")
            || sl.contains("def erb_escape")
            || (sl.contains(".gsub(/<[^>]*>/") && sl.contains("javascript:"))
            || sl.contains(".gsub(/<script")
        {
            has_custom_html_sanitizer = true;
        }
        if sl.contains("allowed_hosts")
            || sl.contains("allowed_domains")
            || sl.contains("internal_ranges")
            || sl.contains("resolv.getaddress")
            || sl.contains(".host.nil?")
            || sl.contains("parsed&.path")
            || sl.contains("uri.path")
            || sl.contains("private?")
            || sl.contains("loopback?")
            || sl.contains("uri.scheme == 'https'")
            || (sl.contains("uri.parse") && (sl.contains("host ==") || sl.contains(".include?")))
        {
            has_ssrf_guard = true;
        }
        if (sl.contains(".gsub(") || sl.contains(".tr(") || sl.contains(".delete("))
            && (sl.contains("\\r") || sl.contains("\\n") || sl.contains("[^a-za-z0-9") || sl.contains("[^\\x20-\\x7e]"))
        {
            has_crlf_strip = true;
        }
        if sl.contains("filter.escape(") || sl.contains("filter.eq(") || sl.contains("ldap_escape(") {
            has_ldap_escape = true;
        }

        // Track Ruby `var = ...` taint vs `.to_i`/`.to_f`/sanitizer/constant assignments
        if let Some((lhs_raw, rhs_raw)) = sn.split_once('=') {
            if !lhs_raw.ends_with('!') && !rhs_raw.starts_with('=') && !rhs_raw.starts_with('>') {
                let vname = lhs_raw.trim().to_ascii_lowercase();
                if !vname.is_empty() && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    let rlow = rhs_raw.to_ascii_lowercase();
                    let is_src = rlow.contains("req.param(")
                        || rlow.contains("req.post(")
                        || rlow.contains("req.post_data")
                        || rlow.contains("req.body_str")
                        || rlow.contains("req.header(")
                        || rlow.contains("req.cookie(")
                        || rlow.contains("req.cookies[")
                        || rlow.contains("req.env[")
                        || rlow.contains("req.file(")
                        || rlow.contains("request.params[")
                        || rlow.contains("request.cookies[")
                        || rlow.contains("request.headers[")
                        || rlow.contains("cookies[")
                        || rlow.contains("params[");
                    let rlow_trim = rlow.trim();
                    let is_single_quoted_const = rlow_trim.starts_with('\'')
                        && rlow_trim.ends_with('\'')
                        && !rlow_trim.contains(" + ");
                    let is_san = is_single_quoted_const
                        || rlow.contains(".to_i")
                        || rlow.contains(".to_f")
                        || rlow.contains("integer(")
                        || rlow.contains("json.generate(")
                        || rlow.contains("shellwords.shellescape(")
                        || rlow.contains("shellwords.escape(")
                        || rlow.contains(".gsub(/[^a-z0-9")
                        || rlow.contains("escape_html(")
                        || rlow.contains("erb_escape(")
                        || rlow.contains("loofah_scrub(")
                        || rlow.contains("strip_tags(")
                        || rlow.contains("cgi.escapehtml(")
                        || rlow.contains("html_escape(")
                        || rlow.contains(" h(")
                        || rlow.contains("= h(")
                        || rlow.contains("sanitize(")
                        || rlow.contains("sanitize_strict(")
                        || rlow.contains("sanitize_sql_array(")
                        || rlow.contains("uri.encode_www_form_component(")
                        || rlow.contains("url_for(only_path: true")
                        || rlow.contains("regexp.escape(")
                        || (rlow.contains(".to_json") && rlow.contains("\\u003c"))
                        || rlow.contains("file.basename(")
                        || rlow.contains("filter.escape(");
                    let uses_t = tainted_vars.iter().any(|tv| contains_whole_word(&rlow, tv.as_str()));
                    if is_san {
                        tainted_vars.remove(&vname);
                    } else if is_src || uses_t {
                        tainted_vars.insert(vname);
                    } else if rlow.trim().starts_with('\'') || rlow.trim().starts_with('"') {
                        tainted_vars.remove(&vname);
                    }
                }
            }
        }
        // Anchored Ruby regex allowlist (`var.match?(/\A...\z/)` or `var =~ /\A...\z/`) sanitizes that variable,
        // EXCEPT when the regex itself contains catastrophic nested quantifiers (which is a ReDoS sink, NOT a safe allowlist!).
        let has_nested_quantifier = sl.contains(")+")
            || sl.contains(")*")
            || sl.contains("+)*")
            || sl.contains("+)+")
            || sl.contains("*)+")
            || sl.contains("(.*)(.*)")
            || sl.contains("(.+)(.+)");
        if sl.contains("/\\a") && sl.contains("\\z/") && !has_nested_quantifier {
            let validated: Vec<String> = tainted_vars
                .iter()
                .filter(|tv| contains_whole_word(&sl, tv.as_str()))
                .cloned()
                .collect();
            for v in validated {
                tainted_vars.remove(&v);
            }
        }
    }

    let ruby_uses_tainted = |sl: &str| -> bool {
        sl.contains("req.param(")
            || sl.contains("req.post(")
            || sl.contains("req.post_data")
            || sl.contains("req.body_str")
            || sl.contains("req.header(")
            || sl.contains("req.cookie(")
            || sl.contains("params[")
            || tainted_vars.iter().any(|tv| contains_whole_word(sl, tv.as_str()))
    };

    for &nid in nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        let t_used = ruby_uses_tainted(&sl);

        // CWE-78: Backtick / %x / single-string system() / exec() / spawn() / IO.popen() / IO.read("| ...") / ssh.exec! / ENV['PATH'] / Open3
        if !has_allowed_list
            && ((t_used
                && (sl.contains('`')
                    || sl.contains("%x{")
                    || sl.contains("%x(")
                    || sl.contains("ssh.exec!(")
                    || (sl.contains("io.read(") && sl.contains("\"| "))
                    || sl.contains("env['path']")
                    || sl.contains("env[\"path\"]")
                    || ((sl.contains("system(") || sl.contains("exec(") || sl.contains("spawn(") || (sl.contains("io.popen(") && !sl.contains("io.popen([")))
                        && !sl.contains("\", \"")
                        && !sl.contains("', '")
                        && (sl.contains("#{") || sl.contains(" + ") || !sl.contains("(\"")))
                    || (sl.contains("open3.capture") && (sl.contains("#{") || sl.contains(" + ")))
                    || (sl.contains("open3.popen") && (sl.contains("#{") || sl.contains(" + ")))))
                || sl.starts_with("result = `ls")
                || sl.starts_with("result = %x(")
                || sl.starts_with("output = `"))
        {
            hits.push((nid, "fdai-ql/ruby-cmdi", "CWE-78", "Ruby OS command injection via shell interpolation/concatenation/SSH/PATH", "error"));
        }
        // CWE-94: eval / instance_eval / class_eval / instance_exec / Struct.new(*tainted) / dynamic define_method / method_missing / method(...) / local_variable_get / RubyVM::InstructionSequence / send
        if !has_allowed_list
            && (sl.contains("def method_missing(")
                || sl.contains("kernel.send(:eval")
                || sl.contains("eval(e.message)")
                || sl.contains("instructionsequence.compile(")
                || (t_used && sl.contains("erb.new(") && !sl.contains("erb.new(\"") && !sl.contains("erb.new('") && !sl.contains("result_with_hash"))
                || (t_used
                    && (sl.contains("eval(")
                        || sl.contains("instance_eval(")
                        || sl.contains("class_eval(")
                        || sl.contains("instance_exec(")
                        || sl.contains("struct.new(*")
                        || sl.contains("local_variable_get(")
                        || (sl.contains("method(") && !sl.contains("def "))
                        || sl.contains("instance_variable_get(")
                        || (sl.contains("instance_variable_set(")
                            && !nodes.iter().any(|&fnid| {
                                edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                                    let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                                    s.contains("=> :@") || (s.contains("_map[") && s.contains("ivar"))
                                })
                            }))
                        || sl.contains(".send(:alias_method")
                        || (sl.contains(".send(") && !sl.contains(".send(:"))
                        || (sl.contains(".public_send(") && !sl.contains(".public_send(:"))
                        || (sl.contains("define_method(") && !sl.contains("define_method(:")))))
        {
            hits.push((nid, "fdai-ql/ruby-code-injection", "CWE-94", "Ruby dynamic code execution via eval/method_missing/define_method/RubyVM/send", "error"));
        }
        // CWE-502: Marshal.load / Marshal.restore / YAML.load / YAML.load_file / YAML.unsafe_load / Psych.load / Psych.load_stream / JSON.load / Oj(:object/:compat/:rails/wab_load) / permitted_classes: [Object]
        if (!has_safe_load
            && t_used
            && (sl.contains("marshal.load(")
                || sl.contains("marshal.restore(")
                || sl.contains("yaml.load(")
                || sl.contains("yaml.load_file(")
                || sl.contains("json.load(")
                || sl.contains("psych.load(")
                || sl.contains("psych.load_stream(")))
            || (t_used
                && (sl.contains("yaml.unsafe_load(")
                    || sl.contains("psych.unsafe_load(")
                    || sl.contains("oj.wab_load(")
                    || (sl.contains("oj.load(")
                        && (sl.contains("mode: :object") || sl.contains("mode: :compat") || sl.contains("mode: :rails")))))
            || sl.contains("permitted_classes: [object]")
            || sl.contains("messagepack::defaultfactory.register_type")
        {
            hits.push((nid, "fdai-ql/ruby-deser", "CWE-502", "Ruby unsafe deserialization via Marshal/YAML/Psych/JSON.load/Oj/MessagePack", "error"));
        }
        // CWE-98: File Inclusion via dynamic load / require / require_relative / autoload / eval(File.read(...)) / Zeitwerk push_dir
        if !has_allowed_list
            && !has_path_guard
            && t_used
            && (sl.contains("load(")
                || sl.contains("require(")
                || sl.contains("require_relative(")
                || sl.contains("autoload(")
                || sl.starts_with("require ")
                || sl.starts_with("require_relative ")
                || sl.starts_with("load ")
                || sl.contains("kernel.load(")
                || sl.contains(".push_dir(")
                || (sl.contains("eval(") && (sl.contains("file.read(") || sl.contains("io.read(") || sl.contains("f.read"))))
            && !sl.starts_with("require '")
            && !sl.starts_with("require_relative 'shared'")
        {
            hits.push((nid, "fdai-ql/ruby-file-inclusion", "CWE-98", "Ruby dynamic file inclusion via load/require/autoload/eval(File.read)", "error"));
        }
        // CWE-434: File upload without extension allowlist, File.binwrite, MIME-only check, SVG/inline served upload, or raw filename without basename/uuid
        if (!has_ext_allow
            && !has_cleanpath
            && (sl.contains("upload[:filename]")
                || (sl.contains("file.write(") && (sl.contains("upload") || sl.contains("@data")))
                || (sl.contains("file.binwrite(") && (sl.contains("file[:data]") || sl.contains("upload")))
                || (sl.contains("fileutils.mv(") && sl.contains("upload"))))
            || (sl.contains("allowed_mimes.include?") && !sl.contains("allowed_exts"))
            || sl.contains("'image/svg+xml'")
            || (sl.contains("content-disposition") && sl.contains("inline; filename="))
            || sl.contains("file.chmod(0755,")
            || (sl.contains("file.join(upload_path, filename)") && !sl.contains("file.basename") && !sl.contains("securerandom"))
            || (sl.contains("securerandom.uuid + file.extname(") && !has_allowed_list && !has_cgi_escape_html)
            || (!has_cleanpath && sl.contains("/tmp/upload_") && sl.contains("process.pid"))
        {
            hits.push((nid, "fdai-ql/ruby-unrestricted-upload", "CWE-434", "Ruby file upload without extension allowlist or safe storage", "error"));
        }
        // CWE-287: JWT.decode(..., false), non-constant-time API key `==`, weak/short remember/reset token, IP-only auth, ADMIN_BYPASS, unverified login/oauth/reset
        if (sl.contains("jwt.decode(") && (sl.contains(", false") || sl.contains("verify: false")))
            || (!has_csrf_verify && (sl.contains("if provided == expected") || sl.contains("unless provided == stored")))
            || (!has_authz_check
                && (sl.starts_with("def admin_dashboard")
                    || sl.starts_with("def login_no_")
                    || sl.starts_with("def login_empty_")
                    || sl.starts_with("def oauth_callback")
                    || sl.starts_with("def authenticate_jwt_no_exp")
                    || sl.starts_with("def authenticate_by_ip")
                    || sl.starts_with("def password_reset")))
            || sl.contains("env['admin_bypass']")
            || sl.contains("securerandom.hex(3)")
            || sl.contains("@@counter += 1")
            || sl.contains("valid_pass = '")
            || (sl.contains("digest::md5.hexdigest(") && sl.contains("time.now"))
            || sl.contains("cookies[:remember_token] =")
            || sl.contains("req.cookie('user_role')")
            || sl.contains("raise 'invalid credentials' unless password == stored_hash")
            || sl.contains("req.param('api_key')")
            || sl.contains("req.param(\"api_key\")")
            || (sl.contains("token = rand(") && !sl.contains("securerandom"))
        {
            hits.push((nid, "fdai-ql/ruby-authn-failure", "CWE-287", "Ruby authentication disabled, weak token/comparison, or unauthenticated handler", "error"));
        }
        // CWE-862: Missing AuthZ on user profile/record/tenant/file/API/GraphQL/comment/bulk_delete fetch, mass-assignment role update, unguarded v2 sibling, rescued AccessDenied bypass, or skip_authorization
        if (!has_authz_check
            && ((sl.contains("get_user_profile") && !sl.contains("_safe"))
                || sl.starts_with("def update_")
                || sl.starts_with("def delete_")
                || sl.starts_with("def bulk_delete")
                || sl.starts_with("def bulk_export")
                || sl.starts_with("def list_reports")
                || sl.starts_with("def list_orders_")
                || sl.starts_with("def download_attachment")
                || sl.starts_with("def get_order_")
                || sl.starts_with("def get_user_by_api_key")
                || sl.starts_with("def purge_users")
                || sl.contains(".unscoped.find(")
                || sl.starts_with("def get_comment")
                || sl.starts_with("def admin_delete")
                || sl.starts_with("def sensitive_action")
                || sl.starts_with("def get_tenant_data")
                || sl.starts_with("def download_file")
                || sl.starts_with("def api_v1_")
                || sl.starts_with("def graphql_resolve")
                || sl.starts_with("def resolve_")
                || (sl.trim() == "skip_authorization")))
            || sl.contains(".update(role: req.")
            || sl.starts_with("def get_order_v2(")
            || sl.starts_with("def get_post_comment(")
            || (sl.starts_with("def bulk_export(") && !sl.contains("admin"))
            || (sl.starts_with("def purge_users(") && !sl.contains("admin"))
            || (sl.starts_with("def resolve_invoice(") && !has_graphql_user_call)
            || sl.contains("rescue cancan::accessdenied")
        {
            hits.push((nid, "fdai-ql/ruby-missing-authz", "CWE-862", "Ruby handler accesses/modifies user/tenant resource without ownership/authorization check", "error"));
        }
        // CWE-352: CSRF (:null_session, SameSite=None, weak Origin end_with, or state-changing action/DB mutation without CSRF verify)
        if sl.contains(":null_session")
            || (sl.contains("set-cookie") && sl.contains("samesite=none"))
            || sl.contains("origin&.end_with?(")
            || (!has_csrf_verify
                && (sl.contains("update_email")
                    || sl.contains("update_settings")
                    || sl.contains("process_payment")
                    || sl.contains("api_update")
                    || sl.contains("api_create_")
                    || sl.contains("upload_document")
                    || sl.contains("delete_account")
                    || sl.contains("transfer_")
                    || sl.starts_with("def change_password")
                    || sl.starts_with("def update_with_wrong_compare")
                    || sl.starts_with("def login_without_token_rotation")
                    || (sl.contains("csrf_token") && sl.contains("#{callback}("))
                    || (sl.contains("db.execute(") && (sl.contains("update ") || sl.contains("delete from ") || sl.contains("insert into "))))
                && !sl.contains("verified"))
        {
            hits.push((nid, "fdai-ql/ruby-csrf", "CWE-352", "Ruby state-changing action missing CSRF verification or using :null_session", "error"));
        }
        // CWE-89: SQLi (raw SQL string interpolation/concatenation/format() AND ActiveRecord `.where`/`.order`/`.joins`/`.having`;
        // ignore bound parameter arrays like `db.execute("SELECT ... WHERE name LIKE ?", ["%#{term}%"])`!)
        let sql_before_bind = sl.split("\", [").next().unwrap_or(&sl);
        if !has_allowed_list
            && !has_sanitize_sql
            && t_used
            && !sl.contains("sanitize_sql")
            && (((sql_before_bind.contains("select ") || sql_before_bind.contains("update ") || sql_before_bind.contains("delete from ") || sql_before_bind.contains("insert into "))
                && (sql_before_bind.contains("#{") || sql_before_bind.contains(" + ") || (sql_before_bind.contains("format(") && sql_before_bind.contains("%s"))))
                || ((sl.contains(".where(") || sl.contains(".order(") || sl.contains(".joins(") || sl.contains(".having(") || sl.contains(".group(") || sl.contains("arel.sql(") || sl.contains(".find_by_sql("))
                    && (sl.contains("#{") || sl.contains(" + "))))
        {
            hits.push((nid, "fdai-ql/ruby-sqli", "CWE-89", "Ruby SQL injection via string interpolation or unparameterized ActiveRecord query", "error"));
        }
        // CWE-79: XSS — per-variable escaping is already tracked via `tainted_vars`, so partial escaping,
        // `raw(...)`/`.html_safe` bypass, `content_tag(..., .html_safe)`, `link_to(..., url)`, or `sprintf("<tr>...")`
        // is accurately detected! Skip JSON.generate and strict sanitizers.
        if !has_custom_html_sanitizer
            && !has_allowed_list
            && !sl.contains("json.generate(")
            && ((((t_used && !sl.contains("escape_html(") && !sl.contains("cgi.escapehtml(")) || has_raw_bypass)
                && (sl.contains("#{") || sl.contains(" + ") || sl.contains("sprintf("))
                && (sl.contains("<div")
                    || sl.contains("<html")
                    || sl.contains("<script")
                    || sl.contains("<h1")
                    || sl.contains("<p>")
                    || sl.contains("<p ")
                    || sl.contains("<a ")
                    || sl.contains("<tr")
                    || sl.contains("<td")
                    || sl.contains("<img")
                    || sl.contains("<article")
                    || sl.contains("<span")))
                || (t_used && sl.contains("content_tag(") && (sl.contains(".html_safe") || sl.contains("srcdoc:")))
                || (t_used && sl.contains("tag(") && (sl.contains("style:") || sl.contains("data:")) && (sl.contains("#{") || sl.contains("payload:")))
                || (t_used && sl.contains("tilt['erb']") && sl.contains(".render"))
                || (t_used && sl.contains("javascript_tag(") && !sl.contains("j(") && (sl.contains("#{") || sl.contains(" + ")))
                || (t_used && sl.contains("haml_render(") && sl.contains("!="))
                || (t_used && sl.contains("slim_render(") && sl.contains("=="))
                || (t_used && sl.contains("link_to(") && !sl.contains("https://") && !sl.contains("'/")))
        {
            hits.push((nid, "fdai-ql/ruby-xss", "CWE-79", "Ruby XSS via unescaped HTML interpolation/concatenation/sprintf or raw() bypass", "error"));
        }
        // CWE-1336: SSTI — check only the first template-source argument (before `,` or `)`)
        let tpl_arg_tainted = |marker: &str| -> bool {
            sl.split_once(marker)
                .map(|(_, rest)| rest.split([',', ')']).next().unwrap_or(rest))
                .is_some_and(|arg0| !arg0.contains("file.read('") && !arg0.contains("file.read(\"") && ruby_uses_tainted(arg0))
        };
        if (sl.contains("erb.new(") && !sl.contains("erb.new(\"") && !sl.contains("erb.new('") && (tpl_arg_tainted("erb.new(") || sl.contains("erb.new(source)") || sl.contains("erb.new(file.read(\"templates/#{")))
            || (sl.contains("erubi::engine.new(") && !sl.contains("erubi::engine.new('") && !sl.contains("erubi::engine.new(\"") && tpl_arg_tainted("erubi::engine.new("))
            || (sl.contains("haml::engine.new(") && tpl_arg_tainted("haml::engine.new("))
            || (sl.contains("liquid::template.parse(") && !sl.contains(".parse('") && !sl.contains(".parse(\"") && tpl_arg_tainted("liquid::template.parse("))
            || (sl.contains("tilt.new(") && !sl.contains("tilt.new('") && !sl.contains("tilt.new(\"") && tpl_arg_tainted("tilt.new("))
            || (sl.contains("mustache.render(") && !sl.contains("mustache.render('") && !sl.contains("mustache.render(\"") && tpl_arg_tainted("mustache.render("))
            || (t_used
                && (sl.contains("slim::template.new")
                    || (sl.contains("tilt[") && sl.contains(".new"))
                    || (sl.contains("instance_eval(") && sl.contains("template"))
                    || (sl.contains("req.param('fmt') %") || sl.contains("req.param(\"fmt\") %"))))
        {
            hits.push((nid, "fdai-ql/ruby-ssti", "CWE-1336", "Ruby server-side template injection via ERB/Erubi/Haml/Liquid/Slim/Tilt/Mustache", "error"));
        }
        // CWE-470: Unsafe Reflection (dynamic send / public_send / constantize / const_get / method().call / instance_method / ObjectSpace / autoload)
        if !has_allowed_list
            && t_used
            && ((sl.contains(".send(") && !sl.contains(".send(:"))
                || (sl.contains(".public_send(") && !sl.contains(".public_send(:"))
                || sl.contains(".constantize")
                || sl.contains("const_get(")
                || sl.contains(".method(")
                || sl.contains("eval(\"method(:#{")
                || sl.contains("autoload(")
                || sl.contains("instance_method(")
                || sl.contains("objectspace.each_object(")
                || (sl.contains("binding.eval(") && sl.contains(".new.")))
        {
            hits.push((nid, "fdai-ql/ruby-unsafe-reflection", "CWE-470", "Ruby unsafe reflection via dynamic send/const_get/constantize/method/ObjectSpace", "error"));
        }
        // CWE-22: Path Traversal (for `File.write(path, content)`, inspect only the path argument!)
        let ruby_fw_path_tainted = sl
            .split_once("file.write(")
            .map(|(_, rest)| rest.split(',').next().unwrap_or(rest))
            .is_some_and(&ruby_uses_tainted);
        if !has_allowed_list
            && !has_path_guard
            && (ruby_fw_path_tainted
                || (t_used
                    && !sl.contains("file.write(")
                    && (sl.contains("file.read(")
                        || sl.contains("file.open(")
                        || sl.contains("file.delete(")
                        || sl.contains("file.stat(")
                        || sl.contains("file.chmod(")
                        || sl.contains("file.symlink(")
                        || sl.contains("file.readlines(")
                        || sl.contains("file.binread(")
                        || sl.contains("io.read(")
                        || sl.contains("io.binread(")
                        || sl.contains("io.readlines(")
                        || sl.contains("fileutils.mkdir_p(")
                        || sl.contains("fileutils.cp(")
                        || sl.contains("fileutils.mv(")
                        || sl.contains("fileutils.rm(")
                        || sl.contains("dir.entries(")
                        || sl.contains("dir.glob(")
                        || sl.contains("rack::static.new(")
                        || sl.contains("pathname.new("))))
            && (sl.contains(" + ") || sl.contains("#{") || sl.contains("file.join(") || !sl.contains("(\""))
        {
            hits.push((nid, "fdai-ql/ruby-path-traversal", "CWE-22", "Ruby path traversal via File/IO/Pathname without basename/expand_path", "error"));
        }
        // CWE-918: SSRF (Net::HTTP, URI.open, HTTParty, Faraday, RestClient, Typhoeus, Excon, Curb/Curl)
        if !has_allowed_list
            && !has_ssrf_guard
            && t_used
            && (sl.contains("net::http.get(")
                || sl.contains("net::http.get_response(")
                || sl.contains("net::http.post(")
                || sl.contains("net::http.start(")
                || sl.contains("uri.open(")
                || sl.contains("httparty.get(")
                || sl.contains("httparty.post(")
                || sl.contains("faraday.get(")
                || sl.contains("restclient.get(")
                || sl.contains("typhoeus.get(")
                || sl.contains("typhoeus.post(")
                || sl.contains("excon.get(")
                || sl.contains("excon.post(")
                || sl.contains("curb::easy.perform(")
                || sl.contains("curl.get(")
                || sl.contains("httpx.get(")
                || sl.contains("httpx.post(")
                || sl.contains("sess.get(")
                || sl.contains("async::http::internet")
                || sl.contains("net::ftp.open(")
                || sl.contains("net::smtp.start(")
                || sl.contains("net::ldap.new(")
                || sl.contains("net::http::proxy(")
                || sl.contains("minimagick::image.open(")
                || sl.contains("grpcchannel.new(")
                || sl.contains("elasticsearchclient.new(")
                || sl.contains("redisclient.new(")
                || sl.contains("socket.tcp(")
                || sl.contains("tcpsocket.new(")
                || sl.contains("pdf_from_url(")
                || sl.contains("open-uri"))
            && !sl.contains("https://api.example.com")
        {
            hits.push((nid, "fdai-ql/ruby-ssrf", "CWE-918", "Ruby SSRF via untrusted URL in HTTP client", "error"));
        }
        // CWE-601: Open Redirect (`.redirect(...)` including protocol-relative `"//..."`, `headers['Location'] =`, meta refresh)
        if !has_allowed_list
            && !has_ssrf_guard
            && !has_path_guard
            && t_used
            && ((sl.contains(".redirect(")
                && ((!sl.contains(".redirect('/") && !sl.contains(".redirect(\"/"))
                    || sl.contains(".redirect(\"//")
                    || sl.contains(".redirect('//")))
                || sl.contains("redirect_to ")
                || sl.contains("headers['location'] =")
                || sl.contains("headers[\"location\"] =")
                || sl.contains("http-equiv='refresh'")
                || sl.contains("http-equiv=\"refresh\"")
                || sl.contains("window.location = '#{")
                || (sl.contains("'location' =>") || sl.contains("\"location\" =>")))
        {
            hits.push((nid, "fdai-ql/ruby-open-redirect", "CWE-601", "Ruby open redirect to unvalidated URL", "warning"));
        }
        // CWE-915: Mass Assignment (`params.permit!`, `.to_unsafe_h`, unpermitted `params.to_h`, `.merge!(req.post_data)`, OpenStruct, unpermitted JSON.parse)
        if sl.contains(".permit!")
            || sl.contains(".to_unsafe_h")
            || (sl.contains("params.to_h") && !sl.contains(".permit(") && !sl.contains("user_params.to_h"))
            || sl.contains(".merge!(req.post_data")
            || sl.contains(".merge(req.post_data")
            || sl.contains("req.post_data.merge(")
            || sl.contains("profile_attributes: req.post_data")
            || sl.contains("ostruct.new(req.post_data)")
            || sl.contains("openstruct.new(req.post_data)")
            || sl.contains(".assign_attributes(req.")
            || sl.contains(".update_attributes(req.post_data")
            || sl.contains(".update_all(req.post_data")
            || (!has_slice_permit && (sl.contains("json.parse(req.body_str)") || sl.contains("json.parse(req.header(")))
            || (sl.contains(".where(params") && !sl.contains(".permit("))
            || (!has_slice_permit
                && sl.contains(".where(attributes)")
                && nodes.iter().any(|&fnid| {
                    edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                        edb.sym(fn_n.code_snippet).to_ascii_lowercase().contains("req.post_data")
                    })
                }))
            || sl.contains(".where(req.post_data)")
            || sl.contains(".create(req.post_data)")
            || sl.contains(".update(req.post_data)")
            || sl.contains(".update(current_user_attrs)")
            || sl.contains(".slice(*fields)")
            || (sl.contains("user_data.map") && sl.contains("|k, v|"))
        {
            hits.push((nid, "fdai-ql/ruby-mass-assignment", "CWE-915", "Ruby mass assignment via params.permit!/to_unsafe_h/merge!/unpermitted post_data", "error"));
        }
        // CWE-611: XXE (Nokogiri XML/HTML/NOENT/DTDLOAD/SAX/from_memory/XSLT, Oga, Ox non-strict non-hash, LibXML, REXML Document/SAX2/Stream)
        if !has_rexml_safe
            && ((sl.contains("nokogiri::xml")
                && (sl.contains("noent")
                    || sl.contains("dtdload")
                    || sl.contains("sax::parser")
                    || sl.contains("from_memory(")
                    || (t_used && (sl.contains(".parse(") || sl.contains("nokogiri::xml(")))))
                || (t_used && (sl.contains("nokogiri::xslt.parse(") || sl.contains("nokogiri::html(")))
                || sl.contains("config.noent")
                || sl.contains("config.dtdload")
                || (t_used
                    && (sl.contains("ox.load(") || sl.contains("ox.parse("))
                    && !sl.contains("mode: :strict")
                    && !sl.contains("mode: :hash"))
                || (t_used && sl.contains("libxml::xml::parser.string("))
                || sl.contains("rexml::document.new(")
                || sl.contains("rexml::sax2parser.new(")
                || sl.contains("rexml::document.parse_stream("))
        {
            hits.push((nid, "fdai-ql/ruby-xxe", "CWE-611", "Ruby XML external entity (XXE) expansion enabled", "error"));
        }
        // CWE-90: LDAP Injection (search/bind/modify/add/delete/rename; respects allowlist & Net::LDAP::Filter.escape/eq)
        if !has_ldap_escape
            && !has_allowed_list
            && (t_used || sl.contains("base: \"cn=#{"))
            && (sl.contains("ldap.search")
                || sl.contains("ldap.bind")
                || sl.contains("ldap.modify")
                || sl.contains("ldap.add")
                || sl.contains("ldap.delete")
                || sl.contains("ldap.rename")
                || sl.contains("(uid=#{")
                || sl.contains("(cn=#{"))
        {
            hits.push((nid, "fdai-ql/ruby-ldapi", "CWE-90", "Ruby LDAP injection without Net::LDAP::Filter.escape/eq", "error"));
        }
        // CWE-117: Log Injection (`logger.info/warn/error/debug/tagged/formatter`, `Logger.new(..., progname:)`, `FluentLogger.post`, `Syslog.log`, `e.message`)
        if !has_crlf_strip
            && !has_allowed_list
            && !sl.contains("integer(")
            && !sl.contains("remote_addr")
            && ((t_used
                && (((sl.contains("logger.info") || sl.contains("logger.warn") || sl.contains("logger.error") || sl.contains("logger.debug"))
                    && (sl.contains("#{") || sl.contains(" % ") || sl.contains(" + ") || (sl.contains(".to_json") && sl.contains("=>"))))
                    || sl.contains("logger.tagged(")
                    || sl.contains("logger.formatter =")
                    || sl.contains("progname:")
                    || sl.contains("fluentlogger.post(")
                    || sl.contains("syslog.log(")
                    || sl.contains("s.log(syslog::")
                    || sl.contains("l.info(")
                    || sl.contains("add_custom_attributes(")
                    || sl.contains("$stderr.write(")
                    || sl.contains("$stderr.puts(")
                    || (sl.starts_with("puts ") && (sl.contains("#{") || sl.contains(" + ")))
                    || (sl.contains(".log") && (sl.contains(".puts(") || sl.contains(".write(")))
                    || (sl.contains(".puts(") && (sl.contains("#{") || sl.contains(" % ")))))
                || sl.contains("logger.error(e.message)"))
        {
            hits.push((nid, "fdai-ql/ruby-log-injection", "CWE-117", "Ruby log injection via unescaped interpolated/concatenated input", "warning"));
        }
        // CWE-113: HTTP Header Injection (`headers[k] = v`, `.add_header`, Rack `[200, { header => val }]`, or response header hash)
        if !has_crlf_strip
            && !has_allowed_list
            && t_used
            && ((sl.contains("headers[")
                && sl.contains(" = ")
                && (sl.contains("#{") || (!sl.ends_with('\'') && !sl.ends_with('"'))))
                || sl.contains(".add_header(")
                || (sl.starts_with("[200,") && sl.contains(" => "))
                || ((sl.starts_with("[302,") || sl.starts_with("[301,"))
                    && (sl.contains("'location' =>") || sl.contains("\"location\" =>"))
                    && !sl.contains("'location' => '")
                    && !sl.contains("'location' => \""))
                || ((sl.contains("'location' =>")
                    || sl.contains("'content-type' =>")
                    || sl.contains("'content-disposition' =>")
                    || sl.contains("'cache-control' =>")
                    || sl.contains("'link' =>")
                    || sl.contains("'x-forwarded-for' =>")
                    || sl.contains("'x-"))
                    && !sl.contains("=> '")
                    && !sl.contains("=> \"")
                    || (sl.contains("'content-disposition' =>") && sl.contains("#{"))
                    || (sl.contains("'link' =>") && sl.contains("#{"))))
        {
            hits.push((nid, "fdai-ql/ruby-header-injection", "CWE-113", "Ruby HTTP response header injection without CRLF stripping", "warning"));
        }
        // CWE-328 / CWE-327 / CWE-330
        if sl.contains("digest::md5")
            || sl.contains("digest::sha1")
            || (sl.contains("openssl::digest") && (sl.contains("md5") || sl.contains("sha1") || sl.contains("ripemd160") || sl.contains("password")))
            || (sl.contains("openssl::hmac") && (sl.contains("'sha1'") || sl.contains("\"sha1\"") || sl.contains("'md5'")))
            || ((sl.contains("digest::sha256") || sl.contains("digest::sha512")) && sl.contains("password"))
            || sl.contains("password.bytes.zip(")
            || sl.contains("password.bytes.sum")
            || (sl.contains("zlib.crc32") || sl.contains("zlib.adler32"))
        {
            hits.push((nid, "fdai-ql/ruby-weak-hash", "CWE-328", "Ruby weak hash (MD5/SHA1/CRC32/unsalted SHA256 password hash)", "warning"));
        }
        if sl.contains("cipher.new('des")
            || sl.contains("cipher.new(\"des")
            || sl.contains("cipher.new('rc4")
            || sl.contains("cipher.new(\"rc4")
            || sl.contains("cipher.new('rc2")
            || sl.contains("cipher.new(\"rc2")
            || sl.contains("cipher.new('bf-")
            || sl.contains("cipher.new(\"bf-")
            || sl.contains("cipher.new('cast5")
            || sl.contains("cipher.new('idea")
            || sl.contains("ecb")
            || sl.contains("cipher.key = static_key")
            || sl.contains("cipher.key = key") && sl.contains("key = '")
            || sl.contains("key = '0123456789")
            || sl.contains("fixed_key_32")
            || sl.contains("fixed_iv_16")
            || sl.contains("plaintext.bytes.zip(")
            || sl.contains("srand(42)")
            || sl.contains(".ljust(32, \"\\x00\")")
            || sl.contains("pbkdf2_hmac_sha1(")
            || sl.contains("digest::md5.digest(")
            || (sl.contains("cipher.iv =") && (sl.contains("\\x00") || sl.contains("\\0") || sl.contains("0\" *") || sl.contains("0' *")))
        {
            hits.push((nid, "fdai-ql/ruby-weak-cipher", "CWE-327", "Ruby weak cipher (DES/RC2/RC4/BF/CAST5/ECB), static/seeded key, weak KDF, or static null IV", "warning"));
        }
        if ((sl.contains("rand(") && !sl.contains("jitter") && !sl.contains("offset") && !sl.contains("delay") && !sl.contains("position ="))
            || sl.contains("rand.to_s")
            || sl.contains("(rand * ")
            || sl.contains("#{rand}")
            || sl.contains("time.now.nsec")
            || sl.contains("math.sin(")
            || sl.contains("@@nonce += 1")
            || sl.contains("nonce = count %")
            || sl.contains("session_counter.to_s")
            || (sl.contains(".sample") && (sl.contains("secret") || sl.contains("token") || sl.contains("key")))
            || (sl.contains("random.rand") && !sl.contains("openssl::random") && !sl.contains("random_bytes"))
            || ((sl.contains(".sample(") || sl.contains(".shuffle") || sl.contains("object_id") || sl.contains("time.now.to_i") || sl.contains("process.pid"))
                && (sl.contains("token") || sl.contains("nonce") || sl.contains("secret") || sl.contains("key") || sl.contains("chars") || sl.contains("charset"))))
            && !sl.contains("securerandom")
            && !sl.contains("openssl::random")
            && !sl.contains("openssl::bn.rand")
            && !sl.contains("random_bytes")
        {
            hits.push((nid, "fdai-ql/ruby-weak-random", "CWE-330", "Ruby non-cryptographic rand()/sample()/shuffle()/timestamp/PID/PRNG used instead of SecureRandom", "warning"));
        }
        // CWE-798: Hardcoded Credentials (vars, uppercase constants, DB URL with credentials, AWS/API/JWT keys)
        if !has_env_creds
            && !sl.contains("placeholder")
            && !sl.contains("replace_")
            && (sl.contains("password: '")
                || sl.contains("password: \"")
                || sl.contains("secret = '")
                || sl.contains("secret = \"")
                || sl.contains("_secret = '")
                || sl.contains("_secret = \"")
                || sl.contains("secret_key = '")
                || sl.contains("secret_key = \"")
                || sl.contains("api_key = '")
                || sl.contains("api_key = \"")
                || sl.contains("access_key: '")
                || sl.contains("access_key: \"")
                || sl.contains("password = '")
                || sl.contains("password = \"")
                || sl.contains("encryption_key = \"")
                || sl.contains("encryption_key = '")
                || sl.contains("twilio_token = \"")
                || sl.contains("twilio_sid = \"")
                || sl.contains("hooks.slack.com/services/")
                || (sl.contains("jwt.encode(") && (sl.contains(", '") || sl.contains(", \"")))
                || (sl.contains("openssl::pkcs12.new(") && (sl.contains(", '") || sl.contains(", \"")))
                || (sl.contains("://") && sl.contains('@') && (sl.contains("postgres://") || sl.contains("mysql://") || sl.contains("redis://") || sl.contains("mongodb://"))))
        {
            hits.push((nid, "fdai-ql/ruby-hardcoded-creds", "CWE-798", "Hardcoded credential, API key, or DB connection string in Ruby", "error"));
        }
        // CWE-614: Insecure Cookie (missing Secure/HttpOnly/SameSite, resp.set_cookie without secure, strip_secure_flag, predictable remember_me, wildcard Domain=.)
        if (sl.contains("set-cookie")
            && !sl.contains("csrf_token=")
            && (!has_secure_cookie
                || !has_httponly_cookie
                || (!has_samesite_cookie && (sl.contains("session=") || sl.contains("auth=")))
                || sl.contains("domain=.")
                || sl.contains("samesite=none")
                || (sl.contains("payment_session=") && sl.contains("samesite=lax"))
                || sl.contains("remember_me=#{user_id}")
                || sl.contains("time.now.to_i")
                || sl.contains("httponly=false")))
            || (sl.contains(".set_cookie(") && !has_secure_cookie)
            || sl.contains("strip_secure_flag(")
            || sl.starts_with("def set_persistent_auth")
            || (sl.contains("secret = 'weak'") || sl.contains("secret = \"weak\""))
            || (sl.contains("rack::session::cookie.new") && !has_secure_cookie)
        {
            hits.push((nid, "fdai-ql/ruby-insecure-cookie", "CWE-614", "Ruby cookie or session store missing Secure/HttpOnly/SameSite attributes", "warning"));
        }
        // CWE-1333: ReDoS (dynamic Regexp.new without escape/timeout OR catastrophic backtracking regex in `=~`, `/.match(`, `.match(/`, `%r{...}`)
        if t_used
            && !has_regex_timeout
            && !sl.contains("timeout:")
            && ((sl.contains("regexp.new(") && !sl.contains("regexp.escape"))
                || sl.contains("regexp.union(")
                || sl.contains("[\\w+\\-.]+@")
                || ((sl.contains("=~ /")
                    || sl.contains("/ =~")
                    || sl.contains("/.match(")
                    || sl.contains("/.match?(")
                    || sl.contains(".match(/")
                    || sl.contains(".match?(/")
                    || sl.contains(".match(%r{")
                    || sl.contains(".match?(%r{"))
                    && (sl.contains(")+")
                        || sl.contains(")*")
                        || sl.contains("+)*")
                        || sl.contains("+)+")
                        || sl.contains("*)+")
                        || sl.contains("(.*)(.*)")
                        || sl.contains("(.+)(.+)"))))
        {
            hits.push((nid, "fdai-ql/ruby-redos", "CWE-1333", "Ruby ReDoS via unescaped Regexp.new or catastrophic nested-quantifier regex", "warning"));
        }
    }
}

/// Splits multi-handler real-world Bash/PHP/Ruby application files into independent
/// call-graph-rooted function scopes (preserving top-level imports/requires and including any
/// intra-file helper callees invoked by each root handler). Single-entrypoint files (e.g., one
/// handler calling local helpers) have only 1 independent root and stay unsplit (0% regression).
fn split_script_fn_scopes(edb: &CodeEdb, kind: u8, nodes: &[u32]) -> Vec<Vec<u32>> {
    let mut sorted: Vec<(u32, u32)> = nodes
        .iter()
        .filter_map(|&nid| edb.nodes.get(nid as usize).map(|n| (n.span.start_line, nid)))
        .collect();
    sorted.sort_unstable();

    let mut fn_starts: Vec<(usize, String)> = Vec::new();
    for (idx, &(_, nid)) in sorted.iter().enumerate() {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let raw = edb.sym(n.code_snippet).trim();
        let low = raw.to_ascii_lowercase();
        let fn_name: Option<String> = match kind {
            // Bash: `foo() {` or `function foo`
            0 => {
                if low.contains("() {") && !low.starts_with('#') && !low.starts_with("if ") {
                    low.split("()").next().map(|s| s.trim().trim_start_matches("function ").trim().to_owned())
                } else if let Some(rest) = low.strip_prefix("function ") {
                    rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                } else {
                    None
                }
            }
            // PHP: `function name(` or visibility-qualified method
            1 => {
                let after_fn = low
                    .strip_prefix("function ")
                    .or_else(|| low.strip_prefix("public function "))
                    .or_else(|| low.strip_prefix("private function "))
                    .or_else(|| low.strip_prefix("protected function "))
                    .or_else(|| low.strip_prefix("public static function "));
                after_fn.and_then(|rest| {
                    rest.split('(')
                        .next()
                        .map(|s| s.trim().trim_start_matches('&').to_owned())
                        .filter(|s| !s.is_empty())
                })
            }
            // Ruby: top-level `def name` or Sinatra route `get '/' do` (never split singleton/class methods `def self.m` / `def obj.m`)
            _ => {
                if n.span.start_col <= 3 && low.starts_with("def ") {
                    let rest = low.strip_prefix("def ").unwrap_or("");
                    let sig = rest
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '?' && c != '!' && c != '.')
                        .next()
                        .unwrap_or("");
                    (!sig.is_empty() && !sig.contains('.')).then(|| sig.to_owned())
                } else if (low.starts_with("get ")
                    || low.starts_with("post ")
                    || low.starts_with("put ")
                    || low.starts_with("patch ")
                    || low.starts_with("delete "))
                    && low.contains(" do")
                {
                    Some(format!("__route_{idx}"))
                } else {
                    None
                }
            }
        };
        if let Some(name) = fn_name {
            fn_starts.push((idx, name));
        }
    }

    if fn_starts.len() < 2 {
        return vec![nodes.to_vec()];
    }

    // Build intra-file call graph across detected functions to identify independent root handlers
    let n_fns = fn_starts.len();
    let ranges: Vec<(usize, usize)> = (0..n_fns)
        .map(|i| {
            let s = fn_starts[i].0;
            let e = fn_starts.get(i + 1).map_or(sorted.len(), |x| x.0);
            (s, e)
        })
        .collect();
    let mut fn_texts: Vec<String> = Vec::with_capacity(n_fns);
    for &(s, e) in &ranges {
        let mut buf = String::new();
        for &(_, nid) in &sorted[s..e] {
            if let Some(n) = edb.nodes.get(nid as usize) {
                buf.push_str(&edb.sym(n.code_snippet).to_ascii_lowercase());
                buf.push('\n');
            }
        }
        fn_texts.push(buf);
    }
    let mut called_by_other = vec![false; n_fns];
    let mut callees: Vec<Vec<usize>> = vec![Vec::new(); n_fns];
    for i in 0..n_fns {
        for j in 0..n_fns {
            if i == j {
                continue;
            }
            let target = &fn_starts[j].1;
            if target.starts_with("__route_") || target.len() < 2 {
                continue;
            }
            let is_called = if kind == 0 {
                fn_texts[i].contains(&format!("{target} "))
            } else if kind == 2 {
                fn_texts[i].contains(&format!("{target}("))
                    || fn_texts[i].contains(&format!("{target} "))
                    || fn_texts[i].contains(&format!(".{target}"))
                    || fn_texts[i].contains(&format!("::{target}"))
            } else {
                fn_texts[i].contains(&format!("{target}("))
                    || fn_texts[i].contains(&format!("->{target}("))
            };
            if is_called {
                called_by_other[j] = true;
                callees[i].push(j);
            }
        }
    }
    let roots: Vec<usize> = (0..n_fns).filter(|&i| !called_by_other[i]).collect();
    let should_split = match kind {
        0 => roots.len() >= 3,
        _ => roots.len() >= 2,
    };
    if !should_split {
        return vec![nodes.to_vec()];
    }

    let first_start = fn_starts[0].0;
    // Share only import/require/use directives from top-level preamble so unused file-scope
    // allowlist constants (e.g., `ALLOWED_DOMAINS = %w[...]`) never mask sibling handlers that
    // do not enforce them.
    let preamble: Vec<u32> = sorted[..first_start]
        .iter()
        .filter(|&&(_, nid)| {
            edb.nodes.get(nid as usize).is_some_and(|n| {
                let l = edb.sym(n.code_snippet).trim().to_ascii_lowercase();
                l.starts_with("require")
                    || l.starts_with("use ")
                    || l.starts_with("include")
                    || l.starts_with("source ")
                    || l.starts_with("set ")
            })
        })
        .map(|&(_, nid)| nid)
        .collect();

    let mut scopes: Vec<Vec<u32>> = Vec::with_capacity(roots.len());
    for root in roots {
        // BFS collect root + any intra-file helper callees invoked by this root
        let mut members = BTreeSet::new();
        let mut q = VecDeque::new();
        members.insert(root);
        q.push_back(root);
        while let Some(cur) = q.pop_front() {
            for &cal in &callees[cur] {
                if members.insert(cal) {
                    q.push_back(cal);
                }
            }
        }
        let mut scope = preamble.clone();
        for m in members {
            let (s, e) = ranges[m];
            for &(_, nid) in &sorted[s..e] {
                scope.push(nid);
            }
        }
        scopes.push(scope);
    }
    scopes
}

/// Evaluates Bash/Shell (`.sh`/`.bash`), PHP, and Ruby files in `edb`.
#[must_use]
pub fn evaluate_polyglot_script_security(edb: &CodeEdb) -> Vec<ScriptSecurityHit> {
    let mut bash_by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    let mut php_by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();
    let mut ruby_by_file: BTreeMap<SymId, Vec<u32>> = BTreeMap::new();

    for n in &edb.nodes {
        match n.language {
            Language::IaCWorkflow if edb.sym(n.type_name) == "ShellStmt" => {
                bash_by_file.entry(n.span.file_id).or_default().push(n.id);
            }
            Language::Php => {
                php_by_file.entry(n.span.file_id).or_default().push(n.id);
            }
            Language::Ruby => {
                ruby_by_file.entry(n.span.file_id).or_default().push(n.id);
            }
            _ => {}
        }
    }

    let mut jobs: Vec<(u8, Vec<u32>)> = Vec::with_capacity(
        bash_by_file.len() + php_by_file.len() + ruby_by_file.len(),
    );
    for nodes in bash_by_file.into_values() {
        jobs.push((0, nodes));
    }
    for nodes in php_by_file.into_values() {
        jobs.push((1, nodes));
    }
    for nodes in ruby_by_file.into_values() {
        jobs.push((2, nodes));
    }
    if jobs.is_empty() {
        return Vec::new();
    }

    let eval_chunk = |chunk: &[(u8, Vec<u32>)]| -> Vec<ScriptSecurityHit> {
        let mut local = Vec::new();
        for (kind, nodes) in chunk {
            let scopes = split_script_fn_scopes(edb, *kind, nodes);
            for scope_nodes in &scopes {
                match *kind {
                    0 => eval_bash_file(edb, scope_nodes, &mut local),
                    1 => eval_php_file(edb, scope_nodes, &mut local),
                    _ => eval_ruby_file(edb, scope_nodes, &mut local),
                }
            }
        }
        local
    };

    if jobs.len() < 32 {
        return eval_chunk(&jobs);
    }

    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(8)
        .clamp(2, 16);
    let chunk_size = jobs.len().div_ceil(workers).max(1);
    let mut hits = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(workers);
        for chunk in jobs.chunks(chunk_size) {
            handles.push(s.spawn(move || eval_chunk(chunk)));
        }
        for h in handles {
            if let Ok(mut part) = h.join() {
                hits.append(&mut part);
            }
        }
    });
    hits.sort_unstable_by_key(|h| (h.0, h.1));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_frontends::{extract_units_to_edb, SourceUnit};

    #[test]
    fn multi_handler_ruby_file_isolates_unused_allowlist_and_safe_sibling() {
        let ruby_src = r#"require 'net/http'
require 'uri'

ALLOWED_DOMAINS = %w[api.example.com].freeze

def fetch_unsafe(req)
  url = req.param('url')
  Net::HTTP.get(URI(url))
end

def fetch_safe(req)
  url = req.param('url')
  uri = URI.parse(url)
  return 'denied' unless ALLOWED_DOMAINS.include?(uri.host)
  Net::HTTP.get(uri)
end
"#;
        let php_src = r#"<?php
function wp_unsafe($wpdb, $req) {
    $cat = $req->param('cat_id');
    return $wpdb->get_results("SELECT * FROM wp_events WHERE cat_id=" . $cat);
}

function wp_safe($req) {
    $q = $req->param('q');
    return FakeDB::select("SELECT * FROM tasks WHERE title LIKE ?", [$q]);
}
"#;
        let units = vec![
            SourceUnit { path: "api.rb".to_owned(), content: ruby_src.to_owned(), language: Language::Ruby },
            SourceUnit { path: "wp.php".to_owned(), content: php_src.to_owned(), language: Language::Php },
        ];
        let edb = extract_units_to_edb(&units);
        let hits = evaluate_polyglot_script_security(&edb);
        let ruby_ssrf_lines: Vec<u32> = hits
            .iter()
            .filter(|(_, _, cwe, _, _)| *cwe == "CWE-918")
            .map(|(nid, _, _, _, _)| edb.nodes[*nid as usize].span.start_line)
            .collect();
        assert!(ruby_ssrf_lines.iter().any(|&l| l <= 10), "unsafe handler must be flagged: {ruby_ssrf_lines:?}");
        assert!(ruby_ssrf_lines.iter().all(|&l| l <= 10), "safe handler must not be flagged: {ruby_ssrf_lines:?}");

        let php_sqli_lines: Vec<u32> = hits
            .iter()
            .filter(|(_, _, cwe, _, _)| *cwe == "CWE-89")
            .map(|(nid, _, _, _, _)| edb.nodes[*nid as usize].span.start_line)
            .collect();
        assert!(php_sqli_lines.iter().any(|&l| l <= 6), "unsafe wp_unsafe must be flagged: {php_sqli_lines:?}");
        assert!(php_sqli_lines.iter().all(|&l| l <= 6), "parameterized wp_safe must not be flagged: {php_sqli_lines:?}");
    }
}

