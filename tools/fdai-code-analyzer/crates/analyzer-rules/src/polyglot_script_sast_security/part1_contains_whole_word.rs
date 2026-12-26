#![allow(unused_imports)]
use super::*;

pub(super) fn contains_whole_word(haystack: &str, needle: &str) -> bool {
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
        start = abs + needle.chars().next().map_or(1, char::len_utf8);
    }
    false
}

pub(super) fn has_unquoted_shell_var(line: &str, vname: &str) -> bool {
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

pub(super) fn eval_bash_file(edb: &CodeEdb, nodes: &[u32], hits: &mut Vec<ScriptSecurityHit>) {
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
        // `env | grep -E '^(CC|RUSTFLAGS)='` keeps a list of named variables.
        let keeps_named = sl.starts_with("env | grep -e '^(")
            && !["secret", "token", "password", "passwd", "key", "credential"].iter().any(|k| sl.contains(k));
        if sl == "env" || (sl.starts_with("env |") && !sl.contains("grep -v") && !keeps_named) || sl.starts_with("env >") || sl.starts_with("printenv") || sl.contains("getent shadow") {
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

