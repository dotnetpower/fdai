// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Container Image Layer Forensics — Ghost Secrets, Config & Hardening Auditor (`forensics.rs`).
//!
//! Catches blind spots missed by Azure Container Registry / Defender for Containers:
//! 1. **Deleted-Layer Ghost Secrets**: secrets written in layer N and deleted via `.wh.*` whiteout
//!    or opaque directory `.wh..wh..opq` in layer N+k — invisible in final rootfs yet permanently
//!    extractable from the pushed tar blob (`fdai.image.ghost-secret-in-deleted-layer`).
//! 2. **Image Config ENV / Build History Secrets**: tokens baked into `ENV`, `ARG`, or Dockerfile
//!    `history[].created_by` commands.
//! 3. **Container Hardening & Privilege Escalation**: root user, SUID/SGID binaries, world-writable
//!    sensitive paths, dangerous exposed ports, and missing healthchecks.
//!
//! All secret values are strictly masked before leaving memory (never emitted verbatim).

use std::collections::BTreeMap;

use crate::loader::LoadedImageManifest;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ImageForensicFinding {
    pub rule_id: String,
    pub cwe_id: String,
    pub severity: String,
    pub category: String,
    pub platform: String,
    pub layer_index: Option<usize>,
    pub layer_digest: String,
    pub layer_created_by: String,
    pub path: String,
    pub line: i64,
    pub ghost_deleted: bool,
    pub masked_preview: String,
    pub title: String,
    pub remediation: String,
}

fn mask_secret_value(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() < 16 {
        return String::from("***REDACTED***");
    }
    let prefix: String = chars.iter().take(3).collect();
    let suffix: String = chars.iter().rev().take(2).collect::<String>().chars().rev().collect();
    format!("{prefix}***{suffix}")
}

fn shannon_entropy(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut counts = [0_usize; 256];
    let bytes = s.as_bytes();
    for &b in bytes {
        counts[usize::from(b)] += 1;
    }
    let len = bytes.len() as f64;
    let mut ent = 0.0_f64;
    for &c in &counts {
        if c > 0 {
            let p = (c as f64) / len;
            ent -= p * p.log2();
        }
    }
    ent
}

fn detect_secret_in_line(line: &str) -> Option<(&'static str, String)> {
    let t = line.trim();
    if t.len() < 12 || t.len() > 4096 {
        return None;
    }
    // Zero-alloc ASCII pre-filter: skip lines lacking any delimiter or known token marker.
    let bytes = t.as_bytes();
    let has_delim = bytes.iter().any(|&b| b == b'=' || b == b':');
    let has_marker = t.contains("BEGIN")
        || t.contains("AKIA")
        || t.contains("ASIA")
        || t.contains("ghp_")
        || t.contains("github_pat_")
        || t.contains("xoxb-")
        || t.contains("sk-proj-")
        || t.contains("sk-ant-")
        || t.contains("sk_live_")
        || t.contains("AIza")
        || t.contains("glpat-")
        || t.contains("SharedAccessSignature");
    if !has_delim && !has_marker {
        return None;
    }
    if t.contains("BEGIN RSA PRIVATE KEY")
        || t.contains("BEGIN OPENSSH PRIVATE KEY")
        || t.contains("BEGIN EC PRIVATE KEY")
        || t.contains("BEGIN PRIVATE KEY")
    {
        return Some(("private-key-pem", String::from("-----BEGIN ***PRIVATE KEY-----")));
    }
    // High-confidence token prefixes
    let prefixes = [
        ("aws-access-key", "AKIA", 20_usize),
        ("aws-sts-key", "ASIA", 20),
        ("github-pat", "ghp_", 30),
        ("github-fine-grained-pat", "github_pat_", 32),
        ("gitlab-pat", "glpat-", 24),
        ("slack-token", "xoxb-", 24),
        ("openai-api-key", "sk-proj-", 28),
        ("anthropic-api-key", "sk-ant-", 28),
        ("stripe-live-key", "sk_live_", 24),
        ("gcp-api-key", "AIza", 35),
        ("azure-storage-key", "AccountKey=", 32),
        ("azure-sas-token", "SharedAccessSignature", 28),
    ];
    for (kind, pfx, min_len) in prefixes {
        if let Some(pos) = t.find(pfx) {
            let tok: String = t[pos..]
                .chars()
                .take_while(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '=' | '+' | '/')
                })
                .collect();
            if tok.len() >= min_len && !tok.to_ascii_lowercase().contains("example") {
                return Some((kind, mask_secret_value(&tok)));
            }
        }
    }
    // Key=Value generic secret with Shannon entropy >= 3.6 (inspect ONLY the LHS key name, never prose values).
    if let Some((raw_key, raw_val)) = t.split_once('=').or_else(|| t.split_once(':')) {
        let key_clean = raw_key
            .trim()
            .trim_start_matches('-')
            .trim()
            .trim_matches(|c| matches!(c, '"' | '\''))
            .to_ascii_lowercase();
        let is_prose_or_meta_key = matches!(
            key_clean.as_str(),
            "id" | "name"
                | "title"
                | "summary"
                | "description"
                | "displayname"
                | "message"
                | "rationale"
                | "remediation"
                | "recommendation"
                | "url"
                | "uri"
                | "path"
                | "rule_id"
                | "ruleid"
                | "category"
                | "comment"
        );
        let sensitive_key = !is_prose_or_meta_key
            && key_clean.len() <= 64
            && !key_clean.contains(' ')
            && [
                "password",
                "passwd",
                "api_key",
                "apikey",
                "secret_key",
                "client_secret",
                "access_token",
                "auth_token",
                "private_key",
                "connection_string",
                "database_url",
            ]
            .iter()
            .any(|k| key_clean.contains(k));
        if sensitive_key {
            let val = raw_val
                .trim()
                .trim_matches(|c| matches!(c, '"' | '\'' | ',' | ';'))
                .trim();
            let vlow = val.to_ascii_lowercase();
            let is_placeholder = val.len() < 14
                || val.contains(' ')
                || val.starts_with('$')
                || val.starts_with("{{")
                || vlow.contains("changeme")
                || vlow.contains("placeholder")
                || vlow.contains("example")
                || vlow.contains("redacted")
                || vlow.contains("dummy");
            if !is_placeholder && shannon_entropy(val) >= 3.55 {
                return Some(("high-entropy-secret", mask_secret_value(val)));
            }
        }
    }
    None
}

/// A line of a public library that only names a password, such as `password=config["password"]`, or
/// a sample password in the documentation of the language itself.
/// It is left out of the findings and reported as a count.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibraryNameMatch {
    pub path: String,
    pub line: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LibrarySource {
    /// Part of the language itself, such as `usr/lib/python3.12/urllib/request.py`.
    Standard,
    /// Installed by a package manager. A private package can lie here too.
    Package,
}

/// Program code in the folders where a language and its package managers keep published libraries.
fn library_source(path: &str) -> Option<LibrarySource> {
    let low = format!("/{}", path.trim_start_matches('/').to_ascii_lowercase());
    let source = [".py", ".pyi", ".js", ".mjs", ".cjs", ".ts", ".rb", ".php", ".go"];
    if !source.iter().any(|ending| low.ends_with(ending)) {
        return None;
    }
    if ["/site-packages/", "/dist-packages/", "/node_modules/", "/usr/share/nodejs/", "/gems/"]
        .iter()
        .any(|folder| low.contains(folder))
    {
        return Some(LibrarySource::Package);
    }
    ["/usr/lib/python3", "/usr/lib64/python3", "/usr/local/lib/python3"]
        .iter()
        .any(|folder| low.starts_with(folder))
        .then_some(LibrarySource::Standard)
}

/// Whether the value after a password-like name is program code that reads the value from somewhere
/// else. A value that is written out, also as the default of a call, is no such line: a private
/// package lies in the same folders, and its secrets must stay findings. The documentation of the
/// language itself writes sample passwords of plain words, such as `passwd='geheim$parole'`; there
/// only a written value with a digit stays a finding.
fn only_names_a_secret(line: &str, library: LibrarySource) -> bool {
    let standard = library == LibrarySource::Standard;
    let Some((_, value)) = line.split_once('=').or_else(|| line.split_once(':')) else {
        return false;
    };
    let value = value.trim();
    if !value.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | '(' | '[' | '{') || (standard && matches!(c, '"' | '\''))) {
        return false;
    }
    let mut quote: Option<char> = None;
    let mut written = String::new();
    let mut code = String::new();
    for c in value.chars() {
        match quote {
            Some(open) if c == open => {
                let sample = standard && !written.contains(|c: char| c.is_ascii_digit());
                if written.len() >= 12 && !written.contains(' ') && !sample {
                    return false;
                }
                written.clear();
                quote = None;
            }
            Some(_) => written.push(c),
            None if matches!(c, '"' | '\'' | '`') => quote = Some(c),
            None => code.push(c),
        }
    }
    // A token without quotes, as in a comment or a sample configuration, is no name of a variable.
    let token = code
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| word.len() >= 12 && word.contains(|c: char| c.is_ascii_digit()) && shannon_entropy(word) >= 3.0);
    // An open quote goes on in the next line, so nobody has seen the whole value.
    !token && quote.is_none()
}

/// Masks any secret literal that may appear inside a Dockerfile `created_by` command string.
#[must_use]
pub fn sanitize_created_by(raw: &str) -> String {
    if detect_secret_in_line(raw).is_some() {
        String::from("[REDACTED_COMMAND_CONTAINING_SECRET]")
    } else {
        raw.chars().take(180).collect()
    }
}
/// Pre-indexed whiteout & opaque-dir lookup table (`path -> max deletion layer index`).
/// Replaces O(L * F) nested layer loops & `format!("{w}/")` allocations with O(path depth) zero-alloc checks.
struct WhiteoutIndex {
    exact_max_layer: BTreeMap<String, usize>,
    opaque_max_layer: BTreeMap<String, usize>,
    root_opaque_max_layer: Option<usize>,
}

impl WhiteoutIndex {
    fn build(manifest: &LoadedImageManifest) -> Self {
        let mut exact_max_layer: BTreeMap<String, usize> = BTreeMap::new();
        let mut opaque_max_layer: BTreeMap<String, usize> = BTreeMap::new();
        let mut root_opaque_max_layer: Option<usize> = None;
        for layer in &manifest.layers {
            for w in &layer.whiteouts {
                let norm = w.trim_matches('/');
                if !norm.is_empty() {
                    exact_max_layer
                        .entry(norm.to_owned())
                        .and_modify(|m| *m = (*m).max(layer.index))
                        .or_insert(layer.index);
                }
            }
            for d in &layer.opaque_dirs {
                let norm = d.trim_matches('/');
                if norm.is_empty() {
                    root_opaque_max_layer = Some(
                        root_opaque_max_layer.map_or(layer.index, |m| m.max(layer.index)),
                    );
                } else {
                    opaque_max_layer
                        .entry(norm.to_owned())
                        .and_modify(|m| *m = (*m).max(layer.index))
                        .or_insert(layer.index);
                }
            }
        }
        Self {
            exact_max_layer,
            opaque_max_layer,
            root_opaque_max_layer,
        }
    }

    fn is_deleted_after(&self, path: &str, layer_idx: usize) -> bool {
        if self.root_opaque_max_layer.is_some_and(|m| m > layer_idx) {
            return true;
        }
        if self.exact_max_layer.is_empty() && self.opaque_max_layer.is_empty() {
            return false;
        }
        let norm = path.trim_matches('/');
        if self
            .exact_max_layer
            .get(norm)
            .is_some_and(|&m| m > layer_idx)
        {
            return true;
        }
        // Walk ancestor directory prefixes without allocating Strings.
        let mut cur = norm;
        while let Some((parent, _)) = cur.rsplit_once('/') {
            if self
                .exact_max_layer
                .get(parent)
                .is_some_and(|&m| m > layer_idx)
                || self
                    .opaque_max_layer
                    .get(parent)
                    .is_some_and(|&m| m > layer_idx)
            {
                return true;
            }
            cur = parent;
        }
        false
    }
}

/// True when a relative link leaves the root of the image. A link that climbs only as far as the root is
/// normal: the debug files of a distribution point to their program in this way.
fn climbs_above_root(path: &str, target: &str) -> bool {
    if target.starts_with('/') {
        return false;
    }
    let folders = path.split('/').filter(|part| !matches!(*part, "" | ".")).count() as i64 - 1;
    let mut depth = folders.max(0);
    target.split('/').any(|part| {
        depth += match part {
            "" | "." => 0,
            ".." => -1,
            _ => 1,
        };
        depth < 0
    })
}

/// Runs full multi-layer forensic auditing across every layer, config, and history entry. The second
/// list holds the lines of public libraries that were left out.
#[must_use]
pub fn audit_image_forensics(
    manifest: &LoadedImageManifest,
) -> (Vec<ImageForensicFinding>, Vec<LibraryNameMatch>) {
    let mut findings: Vec<ImageForensicFinding> = Vec::new();
    let mut left_out: Vec<LibraryNameMatch> = Vec::new();
    let mut seen_keys: BTreeMap<String, ()> = BTreeMap::new();
    let wh_index = WhiteoutIndex::build(manifest);

    // 1. Per-layer file content secret & permission forensics (INCLUDING deleted/whiteout layers!).
    for layer in &manifest.layers {
        for entry in &layer.entries {
            // SUID / SGID privilege escalation bits (`0o4000` / `0o2000`)
            if (entry.mode & 0o6000) != 0 && (entry.entry_type == b'0' || entry.entry_type == 0) {
                let key = format!("suid|{}|{}", manifest.platform, entry.path);
                if seen_keys.insert(key, ()).is_none() {
                    let deleted = wh_index.is_deleted_after(&entry.path, layer.index);
                    if !deleted {
                        findings.push(ImageForensicFinding {
                            rule_id: String::from("fdai.image.suid-sgid-binary"),
                            cwe_id: String::from("CWE-250"),
                            severity: String::from("medium"),
                            category: String::from("image_hardening"),
                            platform: manifest.platform.clone(),
                            layer_index: Some(layer.index),
                            layer_digest: layer.digest.clone(),
                            layer_created_by: layer.created_by.clone(),
                            path: entry.path.clone(),
                            line: 1,
                            ghost_deleted: false,
                            masked_preview: format!("mode=0o{:o}", entry.mode & 0o7777),
                            title: format!(
                                "컨테이너 이미지 내 SUID/SGID 권한 비트 파일 ({}, mode=0o{:o})",
                                entry.path,
                                entry.mode & 0o7777
                            ),
                            remediation: String::from(
                                "Dockerfile에서 `chmod u-s,g-s`로 불필요한 SUID/SGID 비트를 제거하고 allowPrivilegeEscalation: false를 강제하세요.",
                            ),
                        });
                    }
                }
            }

            // Suspicious symlink targets escaping root or pointing to sensitive credential files
            if entry.entry_type == b'2' && !entry.link_target.is_empty() {
                let lt = entry.link_target.trim();
                if climbs_above_root(&entry.path, lt)
                    || lt.ends_with("/etc/shadow")
                    || lt == "/etc/shadow"
                    || lt.contains("/var/run/docker.sock")
                {
                    findings.push(ImageForensicFinding {
                        rule_id: String::from("fdai.image.suspicious-symlink-target"),
                        cwe_id: String::from("CWE-59"),
                        severity: String::from("high"),
                        category: String::from("image_hardening"),
                        platform: manifest.platform.clone(),
                        layer_index: Some(layer.index),
                        layer_digest: layer.digest.clone(),
                        layer_created_by: sanitize_created_by(&layer.created_by),
                        path: entry.path.clone(),
                        line: 1,
                        ghost_deleted: false,
                        masked_preview: format!("symlink -> {lt}"),
                        title: format!("위험 경로/탈출 심볼릭 링크 탐지 ({} -> {lt})", entry.path),
                        remediation: String::from("민감 시스템 파일 또는 상위 경로를 가리키는 심볼릭 링크를 제거하세요."),
                    });
                }
            }

            // Cloud/Kubernetes credential files baked into image layers
            let p_low = entry.path.to_ascii_lowercase();
            if p_low.ends_with(".aws/credentials")
                || p_low.ends_with(".kube/config")
                || p_low.ends_with(".azure/accesstokens.json")
                || p_low.ends_with(".docker/config.json")
            {
                let deleted = wh_index.is_deleted_after(&entry.path, layer.index);
                findings.push(ImageForensicFinding {
                    rule_id: String::from("fdai.image.cloud-credential-file"),
                    cwe_id: String::from("CWE-798"),
                    severity: String::from("critical"),
                    category: String::from("secret"),
                    platform: manifest.platform.clone(),
                    layer_index: Some(layer.index),
                    layer_digest: layer.digest.clone(),
                    layer_created_by: sanitize_created_by(&layer.created_by),
                    path: entry.path.clone(),
                    line: 1,
                    ghost_deleted: deleted,
                    masked_preview: format!("credential_file={}", entry.path),
                    title: format!("클라우드/K8s 자격 증명 파일이 이미지 레이어({})에 포함됨 ({})", layer.index, entry.path),
                    remediation: String::from("이미지에서 클라우드/K8s 자격 증명 파일을 제거하고 Managed Identity/Workload Identity로 전환하세요."),
                });
            }

            // Suspicious startup/cron backdoor scripts (`curl|sh`, `nc -e`, `/dev/tcp/`)
            if (p_low.starts_with("etc/cron") || p_low.starts_with("etc/profile.d/") || p_low == "etc/rc.local")
                && !entry.data.is_empty()
            {
                if let Ok(stxt) = std::str::from_utf8(&entry.data) {
                    let sl = stxt.to_ascii_lowercase();
                    if sl.contains("/dev/tcp/") || sl.contains("nc -e") || (sl.contains("curl ") && sl.contains("| sh")) {
                        findings.push(ImageForensicFinding {
                            rule_id: String::from("fdai.image.suspicious-startup-script"),
                            cwe_id: String::from("CWE-506"),
                            severity: String::from("critical"),
                            category: String::from("image_hardening"),
                            platform: manifest.platform.clone(),
                            layer_index: Some(layer.index),
                            layer_digest: layer.digest.clone(),
                            layer_created_by: sanitize_created_by(&layer.created_by),
                            path: entry.path.clone(),
                            line: 1,
                            ghost_deleted: false,
                            masked_preview: String::from("reverse-shell / remote-pipe in startup script"),
                            title: format!("컨테이너 시작/크론 스크립트 내 의심스러운 원격 실행·백도어 패턴 ({})", entry.path),
                            remediation: String::from("신뢰할 수 없는 시작/크론 스크립트를 제거하고 베이스 이미지 출처를 검증하세요."),
                        });
                    }
                }
            }

            // World-writable sensitive system files (`/etc/passwd`, `/etc/shadow`, `/etc/sudoers`)
            if (entry.mode & 0o0002) != 0
                && matches!(
                    entry.path.as_str(),
                    "etc/passwd" | "etc/shadow" | "etc/group" | "etc/sudoers"
                )
            {
                findings.push(ImageForensicFinding {
                    rule_id: String::from("fdai.image.world-writable-sensitive-file"),
                    cwe_id: String::from("CWE-732"),
                    severity: String::from("high"),
                    category: String::from("image_hardening"),
                    platform: manifest.platform.clone(),
                    layer_index: Some(layer.index),
                    layer_digest: layer.digest.clone(),
                    layer_created_by: layer.created_by.clone(),
                    path: entry.path.clone(),
                    line: 1,
                    ghost_deleted: false,
                    masked_preview: format!("mode=0o{:o}", entry.mode & 0o7777),
                    title: format!("민감 시스템 파일 world-writable 권한 ({})", entry.path),
                    remediation: String::from("chmod 0644 (shadow는 0600)으로 파일 권한을 축소하세요."),
                });
            }

            // Text content secret scanning across ALL layers (catches whiteout-deleted Ghost Secrets!)
            if entry.data.is_empty() || entry.data.len() > 512 * 1024 {
                continue;
            }
            if entry.data.len() >= 4 && &entry.data[..4] == b"\x7fELF" {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&entry.data) else {
                continue;
            };
            // Wave-8: `/etc/passwd` duplicate UID 0 account & `/etc/shadow` empty password hash forensics
            if entry.path == "etc/passwd" {
                for (lidx, pline) in text.lines().enumerate() {
                    let cols: Vec<&str> = pline.split(':').collect();
                    if cols.len() >= 4 && cols[2].trim() == "0" && cols[0].trim() != "root" {
                        findings.push(ImageForensicFinding {
                            rule_id: String::from("fdai.image.passwd-uid0-anomaly"),
                            cwe_id: String::from("CWE-287"),
                            severity: String::from("critical"),
                            category: String::from("image_hardening"),
                            platform: manifest.platform.clone(),
                            layer_index: Some(layer.index),
                            layer_digest: layer.digest.clone(),
                            layer_created_by: sanitize_created_by(&layer.created_by),
                            path: entry.path.clone(),
                            line: (lidx + 1) as i64,
                            ghost_deleted: false,
                            masked_preview: format!("user={} uid=0", cols[0].trim()),
                            title: format!("비표준 UID 0 루트 권한 계정 탐지 ({})", cols[0].trim()),
                            remediation: String::from("root 외 중복 UID 0 계정을 /etc/passwd에서 제거하세요."),
                        });
                    }
                }
            } else if entry.path == "etc/shadow" {
                for (lidx, sline) in text.lines().enumerate() {
                    let cols: Vec<&str> = sline.split(':').collect();
                    if cols.len() >= 2 && cols[1].trim().is_empty() {
                        findings.push(ImageForensicFinding {
                            rule_id: String::from("fdai.image.shadow-empty-password"),
                            cwe_id: String::from("CWE-287"),
                            severity: String::from("critical"),
                            category: String::from("image_hardening"),
                            platform: manifest.platform.clone(),
                            layer_index: Some(layer.index),
                            layer_digest: layer.digest.clone(),
                            layer_created_by: sanitize_created_by(&layer.created_by),
                            path: entry.path.clone(),
                            line: (lidx + 1) as i64,
                            ghost_deleted: false,
                            masked_preview: format!("user={} hash=<empty>", cols[0].trim()),
                            title: format!("/etc/shadow에 빈 패스워드 해시 계정 탐지 ({})", cols[0].trim()),
                            remediation: String::from("빈 패스워드 계정을 `usermod -L`로 잠그거나 삭제하세요."),
                        });
                    }
                }
            }
            let ghost_deleted = wh_index.is_deleted_after(&entry.path, layer.index);
            let library = library_source(&entry.path);
            for (idx, line) in text.lines().enumerate() {
                if let Some((kind, masked)) = detect_secret_in_line(line) {
                    if kind == "high-entropy-secret" && library.is_some_and(|l| only_names_a_secret(line, l)) {
                        left_out.push(LibraryNameMatch { path: entry.path.clone(), line: (idx + 1) as i64 });
                        continue;
                    }
                    let dedup = format!("sec|{}|{}|{}|{}", manifest.platform, layer.index, entry.path, kind);
                    if seen_keys.insert(dedup, ()).is_some() {
                        continue;
                    }
                    let (rule_id, title, remediation) = if ghost_deleted {
                        (
                            String::from("fdai.image.ghost-secret-in-deleted-layer"),
                            format!(
                                "[유령 시크릿] 상위 레이어에서 삭제되었으나 하위 레이어({})에 영구 잔존한 자격 증명 ({kind}: {masked})",
                                layer.index
                            ),
                            String::from(
                                "단순 `rm`으로는 하위 OCI 레이어에서 시크릿이 제거되지 않습니다. 노출된 키를 즉시 폐기·회전하고 Docker BuildKit `--mount=type=secret` 또는 멀티스테이지 빌드로 재빌드하세요.",
                            ),
                        )
                    } else {
                        (
                            String::from("fdai.image.exposed-secret-in-layer"),
                            format!(
                                "컨테이너 이미지 레이어({}) 파일 내 평문 자격 증명 노출 ({kind}: {masked})",
                                layer.index
                            ),
                            String::from(
                                "이미지에서 자격 증명을 제거하고 즉시 키를 회전한 뒤 Azure Key Vault CSI / 런타임 시크릿 주입으로 전환하세요.",
                            ),
                        )
                    };
                    findings.push(ImageForensicFinding {
                        rule_id,
                        cwe_id: String::from("CWE-798"),
                        severity: String::from("critical"),
                        category: String::from("secret"),
                        platform: manifest.platform.clone(),
                        layer_index: Some(layer.index),
                        layer_digest: layer.digest.clone(),
                        layer_created_by: sanitize_created_by(&layer.created_by),
                        path: entry.path.clone(),
                        line: (idx + 1) as i64,
                        ghost_deleted,
                        masked_preview: masked,
                        title,
                        remediation,
                    });
                }
            }
        }
    }

    // 2. OCI Config ENV secrets & TLS/preload security bypass flags
    for (idx, env_entry) in manifest.config.env.iter().enumerate() {
        let env_compact = env_entry.replace(' ', "").to_ascii_lowercase();
        if env_compact.contains("node_tls_reject_unauthorized=0")
            || env_compact.contains("pythonhttpsverify=0")
            || env_compact.starts_with("ld_preload=")
        {
            findings.push(ImageForensicFinding {
                rule_id: String::from("fdai.image.tls-disabled-in-env"),
                cwe_id: String::from("CWE-295"),
                severity: String::from("high"),
                category: String::from("image_hardening"),
                platform: manifest.platform.clone(),
                layer_index: None,
                layer_digest: manifest.digest.clone(),
                layer_created_by: String::from("ENV"),
                path: String::from("oci-config.json#/config/Env"),
                line: (idx + 1) as i64,
                ghost_deleted: false,
                masked_preview: env_entry.chars().take(80).collect(),
                title: format!("컨테이너 ENV에서 TLS 검증 무력화 또는 LD_PRELOAD 설정 ({})", env_entry.split('=').next().unwrap_or("ENV")),
                remediation: String::from("NODE_TLS_REJECT_UNAUTHORIZED=0 / PYTHONHTTPSVERIFY=0 / LD_PRELOAD 환경변수를 제거하고 신뢰 CA 번들을 주입하세요."),
            });
        }
        if let Some((kind, masked)) = detect_secret_in_line(env_entry) {
            findings.push(ImageForensicFinding {
                rule_id: String::from("fdai.image.secret-in-config-env"),
                cwe_id: String::from("CWE-798"),
                severity: String::from("critical"),
                category: String::from("secret"),
                platform: manifest.platform.clone(),
                layer_index: None,
                layer_digest: manifest.digest.clone(),
                layer_created_by: String::from("ENV"),
                path: String::from("oci-config.json#/config/Env"),
                line: (idx + 1) as i64,
                ghost_deleted: false,
                masked_preview: masked.clone(),
                title: format!("OCI 이미지 Config ENV에 하드코딩된 시크릿 ({kind}: {masked})"),
                remediation: String::from(
                    "Dockerfile ENV에서 비밀 값을 제거하고 Kubernetes Secret/Key Vault CSI로 런타임 주입하세요.",
                ),
            });
        }
    }

    // 3. OCI Build History command secrets & unsafe build commands (`curl|sh`, `chmod 777`, `ADD http://`)
    for (idx, h) in manifest.config.history.iter().enumerate() {
        let h_low = h.created_by.to_ascii_lowercase();
        if h_low.contains("chmod 777") || h_low.contains("chmod -r 777") || h_low.contains("add http://") {
            findings.push(ImageForensicFinding {
                rule_id: String::from("fdai.image.unsafe-build-history"),
                cwe_id: String::from("CWE-732"),
                severity: String::from("medium"),
                category: String::from("image_hardening"),
                platform: manifest.platform.clone(),
                layer_index: Some(idx),
                layer_digest: manifest.digest.clone(),
                layer_created_by: sanitize_created_by(&h.created_by),
                path: String::from("oci-config.json#/history"),
                line: (idx + 1) as i64,
                ghost_deleted: false,
                masked_preview: sanitize_created_by(&h.created_by),
                title: String::from("OCI 빌드 이력에 안전하지 않은 명령(chmod 777 또는 HTTP ADD) 포함"),
                remediation: String::from("최소 권한(0644/0755)과 HTTPS + 체크섬 검증 다운로드로 교체하세요."),
            });
        }
        if let Some((kind, masked)) = detect_secret_in_line(&h.created_by) {
            findings.push(ImageForensicFinding {
                rule_id: String::from("fdai.image.secret-in-build-history"),
                cwe_id: String::from("CWE-798"),
                severity: String::from("critical"),
                category: String::from("secret"),
                platform: manifest.platform.clone(),
                layer_index: Some(idx),
                layer_digest: manifest.digest.clone(),
                layer_created_by: mask_secret_value(&h.created_by),
                path: String::from("oci-config.json#/history"),
                line: (idx + 1) as i64,
                ghost_deleted: false,
                masked_preview: masked.clone(),
                title: format!("OCI 이미지 빌드 이력(history) 명령줄에 잔존한 시크릿 ({kind}: {masked})"),
                remediation: String::from(
                    "`docker build --build-arg` 대신 `RUN --mount=type=secret`을 사용하고 노출된 토큰을 즉시 폐기하세요.",
                ),
            });
        }
    }

    // 4. Image Config Hardening: Root User, Dangerous Ports, Missing Healthcheck
    let u_low = manifest.config.user.trim().to_ascii_lowercase();
    if u_low.is_empty() || u_low == "root" || u_low == "0" || u_low.starts_with("0:") || u_low.starts_with("root:") {
        findings.push(ImageForensicFinding {
            rule_id: String::from("fdai.image.runs-as-root"),
            cwe_id: String::from("CWE-250"),
            severity: String::from("high"),
            category: String::from("image_hardening"),
            platform: manifest.platform.clone(),
            layer_index: None,
            layer_digest: manifest.digest.clone(),
            layer_created_by: String::from("config.User"),
            path: String::from("oci-config.json#/config/User"),
            line: 1,
            ghost_deleted: false,
            masked_preview: if u_low.is_empty() {
                String::from("User=<unset:root>")
            } else {
                format!("User={}", manifest.config.user)
            },
            title: String::from("컨테이너 이미지 기본 실행 사용자가 root(UID 0)로 설정됨"),
            remediation: String::from(
                "Dockerfile 최종 스테이지에 비루트 사용자(예: `USER 65532:65532` 또는 `nonroot`)를 명시하세요.",
            ),
        });
    }

    for port in &manifest.config.exposed_ports {
        let num = port.split('/').next().unwrap_or("");
        if matches!(num, "22" | "23" | "2375" | "2376" | "3306" | "3389" | "5432" | "6379" | "27017") {
            findings.push(ImageForensicFinding {
                rule_id: String::from("fdai.image.dangerous-exposed-port"),
                cwe_id: String::from("CWE-200"),
                severity: String::from("high"),
                category: String::from("image_hardening"),
                platform: manifest.platform.clone(),
                layer_index: None,
                layer_digest: manifest.digest.clone(),
                layer_created_by: String::from("EXPOSE"),
                path: String::from("oci-config.json#/config/ExposedPorts"),
                line: 1,
                ghost_deleted: false,
                masked_preview: port.clone(),
                title: format!("위험 관리·데이터베이스 포트 노출 (CIS Docker · EXPOSE {port})"),
                remediation: String::from("컨테이너에서 SSH/Docker 소켓/RDP/직접 DB 포트 노출을 제거하세요."),
            });
        }
    }

    if !manifest.config.has_healthcheck {
        findings.push(ImageForensicFinding {
            rule_id: String::from("fdai.image.missing-healthcheck"),
            cwe_id: String::from("CWE-693"),
            severity: String::from("low"),
            category: String::from("image_hardening"),
            platform: manifest.platform.clone(),
            layer_index: None,
            layer_digest: manifest.digest.clone(),
            layer_created_by: String::from("config.Healthcheck"),
            path: String::from("oci-config.json#/config/Healthcheck"),
            line: 1,
            ghost_deleted: false,
            masked_preview: String::from("Healthcheck=null"),
            title: String::from("컨테이너 이미지에 HEALTHCHECK 명령 미정의"),
            remediation: String::from("Dockerfile에 HEALTHCHECK 또는 K8s liveness/readiness probe를 구성하세요."),
        });
    }

    (findings, left_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::{ExtractedLayer, ImageConfigSummary};

    #[test]
    fn a_link_is_suspicious_only_when_it_leaves_the_image() {
        let debug = "usr/lib/debug/.build-id/ae/68bf.debug";
        assert!(!climbs_above_root(debug, "../../../../../usr/lib/debug/usr/bin/bsdtar.debug"));
        assert!(!climbs_above_root("usr/lib/libssl.so.3", "libssl.so.3.0.13"));
        assert!(!climbs_above_root("usr/bin/tool", "/opt/tool/../../usr/bin/other"));
        assert!(climbs_above_root(debug, "../../../../../../etc/passwd"));
        assert!(climbs_above_root("app/link", "sub/../../../host"));
    }

    #[test]
    fn wave9_whiteout_index_handles_exact_parent_opaque_and_layer_order() {
        let manifest = LoadedImageManifest {
            image_ref: String::from("test:w9"),
            platform: String::from("linux/amd64"),
            digest: String::from("sha256:test"),
            config: ImageConfigSummary::default(),
            layers: vec![
                ExtractedLayer {
                    index: 0,
                    digest: String::from("sha256:l0"),
                    created_by: String::new(),
                    entries: Vec::new(),
                    whiteouts: Vec::new(),
                    opaque_dirs: Vec::new(),
                },
                ExtractedLayer {
                    index: 1,
                    digest: String::from("sha256:l1"),
                    created_by: String::new(),
                    entries: Vec::new(),
                    whiteouts: vec![String::from("app/.env"), String::from("tmp/secret_dir")],
                    opaque_dirs: vec![String::from("var/cache/creds")],
                },
                ExtractedLayer {
                    index: 2,
                    digest: String::from("sha256:l2"),
                    created_by: String::new(),
                    entries: Vec::new(),
                    whiteouts: Vec::new(),
                    opaque_dirs: Vec::new(),
                },
            ],
            referrers: Vec::new(),
        };
        let idx = WhiteoutIndex::build(&manifest);
        assert!(idx.is_deleted_after("app/.env", 0));
        assert!(idx.is_deleted_after("tmp/secret_dir/token.txt", 0));
        assert!(idx.is_deleted_after("var/cache/creds/key.pem", 0));
        // Re-created in layer 2 (after layer 1 whiteout) is NOT ghost-deleted!
        assert!(!idx.is_deleted_after("app/.env", 2));
        assert!(!idx.is_deleted_after("etc/normal.conf", 0));
    }

    #[test]
    fn short_secret_fully_redacted_and_cloud_prefixes_detected() {
        assert_eq!(mask_secret_value("short9tok"), "***REDACTED***");
        assert_eq!(mask_secret_value("123456789012345"), "***REDACTED***");
        assert!(detect_secret_in_line("AWS_KEY=ASIA1234567890ABCDEF").is_some());
        assert!(detect_secret_in_line("TOKEN=glpat-abcdefghijklmnopqrstuvwx").is_some());
        assert!(detect_secret_in_line("SAS=SharedAccessSignature=sr=https%3A%2F%2Fx&sig=abc").is_some());
    }
}

#[cfg(test)]
mod library_tests {
    use super::*;
    use crate::loader::{ExtractedLayer, TarEntry};

    fn audit(files: &[(&str, &str)]) -> (Vec<ImageForensicFinding>, Vec<LibraryNameMatch>) {
        let entries = files
            .iter()
            .map(|(path, text)| TarEntry { path: (*path).to_string(), data: text.as_bytes().to_vec(), ..TarEntry::default() })
            .collect();
        let layer = ExtractedLayer {
            index: 0,
            digest: String::new(),
            created_by: String::new(),
            entries,
            whiteouts: Vec::new(),
            opaque_dirs: Vec::new(),
        };
        let (mut found, left_out) = audit_image_forensics(&LoadedImageManifest { layers: vec![layer], ..LoadedImageManifest::default() });
        found.retain(|f| f.category == "secret");
        (found, left_out)
    }

    const LIBRARY: &str = "usr/lib/python3.12/site-packages/pip/_vendor/urllib3/connection.py";

    #[test]
    fn a_library_that_only_names_a_password_is_counted_and_not_reported() {
        let code = "key_password=self.key_password,\n\
                    proxy_password=self._socks_options[\"password\"],\n\
                    password = password.encode(\"utf-8\")  # type: ignore[assignment]\n\
                    self.password = config['password']\n\
                    self.password == getattr(other, \"password\", None),\n";
        let (found, left_out) = audit(&[(LIBRARY, code)]);
        assert!(found.is_empty(), "{found:?}");
        assert_eq!(left_out.len(), 3, "{left_out:?}");
        assert_eq!(left_out[0], LibraryNameMatch { path: LIBRARY.to_string(), line: 1 });
    }

    /// A private package is installed in the same folder as the public ones.
    #[test]
    fn a_written_secret_stays_a_finding_wherever_it_lies() {
        for line in [
            "password = \"xK9vQ2mZ7pLw4RtB\"",
            "password = os.getenv(\"DB_PASSWORD\",\"xK9vQ2mZ7pLw4RtB\")",
            "api_key: xK9vQ2mZ7pLw4RtB",
            "auth_token = eyJhbGciOiJI9.eyJzdWIiOiIx4.SflKxwRJSMeKKF2",
            "client_secret = \"xK9vQ2mZ7pLw4RtB",
        ] {
            let after_names = format!("password = self._options[\"password\"]\n{line}\n");
            for path in [LIBRARY, "app/settings.py", "app/node_modules/shop/index.js"] {
                let (found, _) = audit(&[(path, &after_names)]);
                assert!(!found.is_empty(), "{path}: {line}");
                if path != "app/settings.py" {
                    assert_eq!(found[0].line, 2, "{path}: {line}");
                }
            }
        }
        // A known kind of key, and a file that is no program code, are never left out.
        let key = format!("password = load(AKIA{})", "Q7ZK2M4P9RTW3XVB");
        assert_eq!(audit(&[(LIBRARY, &key)]).0.len(), 1);
        let settings = "db_password=config.password.value.of.shop\n";
        assert_eq!(audit(&[("usr/lib/python3.12/site-packages/shop/settings.ini", settings)]).0.len(), 1);
        // The language documents itself with sample passwords. A package does not get that benefit.
        let sample = "    passwd='geheim$parole')\n";
        let (found, left_out) = audit(&[("usr/lib/python3.12/urllib/request.py", sample)]);
        assert_eq!((found.len(), left_out.len()), (0, 1));
        assert_eq!(audit(&[(LIBRARY, sample)]).0.len(), 1);
        assert_eq!(audit(&[("app/usr/lib/python3.12/shop.py", sample)]).0.len(), 1);
        for line in ["password = \"xK9vQ2mZ7pLw4RtB\"\n", "password = \"xK9vQ2mZ7pLw4RtB\n"] {
            assert_eq!(audit(&[("usr/local/lib/python3.12/shop.py", line)]).0.len(), 1);
        }
        // Own code is judged as before.
        let (found, left_out) = audit(&[("app/main.py", "proxy_password=self._socks_options[\"password\"]\n")]);
        assert_eq!((found.len(), left_out.len()), (1, 0));
    }
}
