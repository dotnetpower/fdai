// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_is_concrete_instance_identif` split from `conversation_grounding`.

#[allow(unused_imports)]
use super::*;


/// Distinguish concrete resource/incident/rule instance IDs (e.g. `avatar-worker-01`,
/// `aks-fdai-dev-wus3`, `INC-1001`, `rg-prod-01`) from UI routes (`/settings/iam`),
/// slash commands (`/risks`), ISO dates (`2026-11-30`), technical standards/versions
/// (`tls-1.2`, `cvss-3.1`, `python-3.12`, `utf-8`, `p0-p1`, `d-14`), or plain prose/CLI snippets.
pub(super) fn is_concrete_instance_identifier(tok: &str) -> bool {
    let t = tok.trim();
    if t.len() < 4 || t.contains(' ') || t.starts_with('/') || t.starts_with('-') {
        return false;
    }
    // Ignore ISO dates/timestamps like 2026-11-30 or 2026-11-30T00:49:41Z
    if t.len() >= 10
        && t.as_bytes()[0..4].iter().all(u8::is_ascii_digit)
        && t.as_bytes().get(4) == Some(&b'-')
    {
        return false;
    }
    let low = t.to_ascii_lowercase();
    // Ignore ordinary English numeric-hyphenated durations/counts/ordinals like `7-day`, `30-day`,
    // `24-hour`, `2-week`, `1-month`, `3-hop`, `2-step`, `3-tier`, `0-shot`, `24-hr`.
    if let Some((num_part, unit_part)) = low.split_once('-') {
        // `95th-percentile` and `1st-level`.
        let place = ["st", "nd", "rd", "th"].iter().find_map(|end| num_part.strip_suffix(end));
        if place.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) && unit_part.bytes().all(|b| b.is_ascii_alphabetic()) {
            return false;
        }
        if !num_part.is_empty()
            && num_part.bytes().all(|b| b.is_ascii_digit())
            && matches!(
                unit_part,
                "day"
                    | "days"
                    | "week"
                    | "weeks"
                    | "month"
                    | "months"
                    | "year"
                    | "years"
                    | "hour"
                    | "hours"
                    | "hr"
                    | "hrs"
                    | "min"
                    | "mins"
                    | "minute"
                    | "minutes"
                    | "sec"
                    | "secs"
                    | "second"
                    | "seconds"
                    | "hop"
                    | "hops"
                    | "step"
                    | "steps"
                    | "tier"
                    | "tiers"
                    | "way"
                    | "fold"
                    | "part"
                    | "level"
                    | "phase"
                    | "stage"
                    | "turn"
                    | "turns"
                    | "shot"
                    | "node"
                    | "nodes"
                    | "item"
                    | "items"
                    | "match"
                    | "resource"
                    | "type"
                    | "group"
                    | "vm"
                    | "rule"
                    | "incident"
                    | "finding"
                    | "alert"
                    | "change"
                    | "subscription"
                    | "region"
                    | "pair"
                    | "row"
                    | "column"
                    | "entry"
                    | "agent"
                    | "subnet"
                    | "child"
                    | "member"
                    | "safeguard"
                    | "point"
                    | "line"
                    | "edge"
                    | "relation"
            )
        {
            return false;
        }
    }
    let ascii_id = t
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'));
    if !ascii_id || !t.bytes().any(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    let hyphen_count = t.bytes().filter(|&b| b == b'-').count();
    let has_digit = t.bytes().any(|b| b.is_ascii_digit());

    // English compounds such as `AKS-related` or `VM-level` describe, they do not name a resource.
    if let Some((head, tail)) = low.split_once('-') {
        if head.bytes().all(|b| b.is_ascii_alphabetic())
            && matches!(
                tail,
                "related" | "relevant" | "based" | "specific" | "wide" | "level" | "only" | "managed"
                    | "owned" | "hosted" | "facing" | "side" | "like" | "type" | "bound" | "enabled"
                    | "backed" | "connected" | "scoped" | "generated" | "name" | "names" | "id" | "ids"
            )
        {
            return false;
        }
    }

    // Always strictly verify unmistakable cloud / operational instance prefixes first
    let strict_known_prefix = [
        "inc-", "rg-", "aks-", "vm-", "kv-", "pg-", "fw-", "afw-", "nsg-", "vnet-", "acr-",
        "aca-", "fdai-", "avatar-", "corr-", "cs-sec-", "cs-trivy-", "cve-", "ghsa-",
    ]
    .iter()
    .any(|p| low.starts_with(p));
    if strict_known_prefix {
        return true;
    }

    // Short prefixes that can collide with ordinary English compounds (`ci-cd`, `ca-cert`,
    // `app-service`, `sub-domain`, `pod-security`) require either a digit or 2+ hyphens
    // (e.g. `ca-fdai-operator`, `ci-fdai-console-v1`, `pod-web-01`, `sub-001`).
    let compound_known_prefix = ["ca-", "ci-", "sub-", "pod-", "app-", "func-"]
        .iter()
        .any(|p| low.starts_with(p));
    if compound_known_prefix {
        return has_digit || hyphen_count >= 2;
    }

    // Ignore obvious CLI/SQL/HTTP/model/standard/version/duration tokens
    if matches!(
        low.as_str(),
        "read-only"
            | "postgres-direct"
            | "operator-service"
            | "in-progress"
            | "not-measured"
            | "v-claim"
            | "auto-approve"
            | "dry-run"
            | "azure-openai"
            | "azure-openai-keyless"
            | "zero-hallucination"
            | "fail-closed"
            | "non-exhaustive"
            | "x86-64"
            | "arm-64"
            | "aarch-64"
            | "utf-8"
            | "utf-16"
            | "base-64"
            | "sha-256"
            | "sha-512"
            | "http-1"
            | "http-1.1"
            | "http-2"
            | "http-3"
            | "tls-1.2"
            | "tls-1.3"
            | "oauth-2"
            | "oauth-2.0"
            | "a3-h"
            | "a3-e"
            | "t0-t1"
            | "t0-t2"
            | "t1-t2"
            | "p0-p1"
            | "p0-p2"
            | "p0-p3"
            | "p1-p2"
            | "p1-p3"
            | "p2-p3"
    ) {
        return false;
    }

    let non_instance_prefixes = [
        "gpt-", "sha256", "sha-", "md5-", "http-", "https-", "tls-", "ssl-", "oauth-", "oidc-",
        "utf-", "iso-", "rfc-", "nist-", "owasp-", "cis-", "soc-", "cvss-", "epss-", "cwe-",
        "python-", "py-", "node-", "nodejs-", "rust-", "rustc-", "go-", "java-", "jdk-",
        "dotnet-", "k8s-", "kube-", "ubuntu-", "debian-", "alpine-", "linux-", "rhel-",
        "windows-", "arm-", "x86-", "amd-", "aes-", "rsa-", "ecdsa-", "base-", "d-", "v1-",
        "v2-", "v3-", "v4-", "p0-", "p1-", "p2-", "p3-", "a0-", "a1-", "a2-", "a3-", "a4-",
        "t0-", "t1-", "t2-", "fg-", "cargo-", "pip-", "npm-", "pnpm-", "yarn-", "uv-", "trivy-",
        "semgrep-", "codeql-", "gitleaks-", "sarif-", "sbom-", "spdx-", "cyclonedx-", "idna-",
        "pillow-", "urllib-", "urllib3-", "requests-", "openssl-", "zlib-", "curl-", "nginx-",
        "envoy-", "coredns-", "containerd-", "runc-", "helm-", "terraform-", "bicep-", "az-",
        "kubectl-", "docker-", "podman-", "systemd-", "step-", "tier-", "phase-", "stage-",
        "err-", "rc-", "beta-", "alpha-", "es-", "env-",
    ];
    if non_instance_prefixes.iter().any(|p| low.starts_with(p)) {
        return false;
    }

    let non_instance_suffixes = [
        "-day", "-days", "-hour", "-hours", "-min", "-mins", "-sec", "-secs", "-ms", "-bit",
        "-bits", "-tier", "-level", "-stage", "-phase", "-step", "-mode", "-only", "-free",
        "-based", "-safe", "-first", "-ready", "-check", "-guard", "-pack", "-group",
    ];
    if non_instance_suffixes.iter().any(|s| low.ends_with(s)) {
        return false;
    }

    let has_hyphen = hyphen_count > 0;
    let has_underscore = t.contains('_');
    if !((has_hyphen || has_underscore) && has_digit) && !is_plain_cloud_alnum_instance(t) {
        return false;
    }

    // Exclude `<word>-<major>.<minor>[.<patch>]` semver-like package/protocol version strings
    // (e.g. `serde-1.0.210`, `fastapi-0.115`) when not a known cloud/operational prefix.
    if let Some((head, tail)) = low.rsplit_once('-') {
        if !head.is_empty()
            && tail.contains('.')
            && tail
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.')
        {
            return false;
        }
    }

    // Exclude ordinary snake_case code/metric identifiers that are not cloud resources
    if has_underscore && !has_hyphen {
        let snake_cloud_hint = [
            "aks_", "vm_", "rg_", "kv_", "pg_", "nsg_", "vnet_", "acr_", "aca_", "fdai_",
            "prod_", "dev_", "stg_", "db_", "worker_", "cluster_", "node_", "pod_", "inc_",
            "storage_", "redis_", "cosmos_",
        ]
        .iter()
        .any(|p| low.starts_with(p) || low.contains(&format!("_{p}")));
        if !snake_cloud_hint {
            return false;
        }
    }

    true
}

/// Detect hyphen-less digit-suffixed cloud instance slugs in plain text (e.g. `prodaks01`,
/// `storageacct99`, `vmworker02`, `akscluster1`) while rejecting ordinary words/versions.
pub(super) fn is_plain_cloud_alnum_instance(tok: &str) -> bool {
    let t = tok.trim();
    if t.len() < 7 || t.len() > 40 || !t.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    let low = t.to_ascii_lowercase();
    let ends_with_digits = low
        .as_bytes()
        .last()
        .is_some_and(u8::is_ascii_digit);
    let starts_with_alpha = low
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic);
    if !(starts_with_alpha && ends_with_digits) {
        return false;
    }
    let cloud_stems = [
        "aks", "vm", "vnet", "nsg", "storageacct", "storage", "worker", "cluster", "postgres",
        "redis", "cosmos", "keyvault", "bastion", "firewall", "gateway", "subnet",
    ];
    let env_prefixes = ["prod", "dev", "stg", "stage", "test", "my", "fdai", "az"];
    cloud_stems.iter().any(|stem| low.contains(stem))
        && (env_prefixes.iter().any(|p| low.starts_with(p))
            || cloud_stems.iter().any(|stem| low.starts_with(stem)))
}

/// Extract an explicitly stated total resource count (supports Korean, English case-insensitive,
/// bold Markdown, and Markdown table cells like `| 전체 리소스 | 2,249 |`).
pub(super) fn extract_claimed_total_resources(text: &str) -> Option<i64> {
    if let Some(table_val) = extract_markdown_table_metric(
        text,
        &[
            "전체 리소스",
            "전체 관측 리소스",
            "total resources",
            "total observed resources",
        ],
    ) {
        return Some(table_val);
    }
    let lc = text.to_ascii_lowercase();
    let anchors = [
        "전체 리소스 ",
        "전체 리소스는 ",
        "관측된 리소스는 ",
        "전체 관측 리소스 ",
        "총 리소스 ",
        "총 관측 리소스 ",
        "total resources: ",
        "total observed resources: ",
        "total of ",
    ];
    for anchor in anchors {
        if let Some(pos) = lc.find(anchor) {
            let tail = &lc[pos + anchor.len()..];
            // "전체 리소스 목록은 ... 생성 29건": a number further on counts something else.
            if narrower_noun_follows(tail) || !number_stands_close(tail) {
                continue;
            }
            if anchor == "total of " && !counts_whole_resource_inventory_en(tail) {
                continue;
            }
            // "실패 상태로 관측된 리소스는 9개" counts the failed ones, not the inventory.
            if anchor == "관측된 리소스는 " && !stands_alone_or_after_a_total_word(&lc[..pos]) {
                continue;
            }
            if let Some(n) = parse_leading_int(tail) {
                return Some(n);
            }
        }
    }
    // Also catch natural Korean quantifier-first phrasing ("총 12개의 리소스", "전체 12건의 리소스").
    for prefix in ["총 ", "전체 "] {
        let mut rest = lc.as_str();
        while let Some(pos) = rest.find(prefix) {
            let (before, tail) = (&rest[..pos], &rest[pos + prefix.len()..]);
            if let Some(n) = parse_leading_int(tail) {
                let starts_with_number = tail
                    .trim_start_matches(['*', ' ', '약'])
                    .starts_with(|c: char| c.is_ascii_digit());
                if starts_with_number && !follows_another_count(before) && counts_whole_resource_inventory(tail) {
                    return Some(n);
                }
            }
            rest = tail;
        }
    }
    None
}

/// Whether `12개의 리소스 ...` counts the whole inventory. A narrower noun ("47개의 리소스 그룹",
/// "10대의 중지된 리소스") is another figure, and comparing it with the inventory total would reject a
/// correct answer.
fn counts_whole_resource_inventory(tail: &str) -> bool {
    let after_number = tail
        .trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, ',' | '*' | ' '))
        .trim_start_matches(['개', '건', '의', '*', ' ']);
    let noun = ["관측된 ", "관측 ", "azure ", "클라우드 "]
        .iter()
        .fold(after_number, |rest, word| rest.strip_prefix(word).unwrap_or(rest));
    let Some(rest) = noun.strip_prefix("리소스") else {
        return false;
    };
    !narrower_noun_follows(rest) && !is_the_scope_of_another_count(rest)
}

/// "전체 157개 리소스에서 열린 위반은 749건" names the resources that hold the violations.
fn is_the_scope_of_another_count(rest: &str) -> bool {
    let sentence = rest.split(['.', '\n']).next().unwrap_or("");
    ["에서", "에 "].iter().any(|particle| sentence.starts_with(particle))
        && ["위반", "발견", "변경", "생성", "수정", "삭제", "알림", "인시던트"]
            .iter()
            .any(|subject| sentence.contains(subject))
}

/// "삭제 변경은 525건, 총 386개 리소스" names the resources that were deleted.
fn follows_another_count(before: &str) -> bool {
    let sentence = before.rsplit(['.', '\n']).next().unwrap_or("");
    ["위반", "변경", "생성", "삭제"].iter().any(|subject| sentence.contains(subject))
}

fn number_stands_close(tail: &str) -> bool {
    let before: String = tail.chars().take_while(|c| !c.is_ascii_digit()).take(10).collect();
    before.chars().count() <= 8 && !before.contains(['.', '\n', '|'])
}

/// Whether the words after a label turn it into another figure: `전체 리소스` against
/// `전체 리소스 그룹`.
fn narrower_noun_follows(rest: &str) -> bool {
    let rest = rest.trim_start_matches([' ', '*']);
    [
        "그룹", "유형", "종류", "타입", "간", "관계", "연결", "링크", "노드", "목록", "group", "type", "link",
    ]
    .iter()
    .any(|word| rest.starts_with(word))
}

/// The English form: `total of 855 observed Azure resources`, not `total of 63 incidents`.
fn counts_whole_resource_inventory_en(tail: &str) -> bool {
    let after_number = tail.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, ',' | '*' | ' '));
    let noun = ["observed ", "measured ", "azure ", "cloud "]
        .iter()
        .fold(after_number, |rest, word| rest.strip_prefix(word).unwrap_or(rest));
    noun.strip_prefix("resource")
        .is_some_and(|rest| !narrower_noun_follows(rest.trim_start_matches('s')))
}

fn stands_alone_or_after_a_total_word(before: &str) -> bool {
    let before = before.trim_end();
    before.is_empty()
        || before.ends_with(['.', '\n', ',', ':', '-', '*'])
        || ["전체", "현재", "총", "기준"].iter().any(|word| before.ends_with(word))
}

/// Whether the answer states `value` as a number of its own, with or without thousands separators.
pub(super) fn states_number(text: &str, value: i64) -> bool {
    text.split(|c: char| !c.is_ascii_digit() && c != ',')
        .any(|token| token.replace(',', "").parse::<i64>() == Ok(value))
}

/// Extract an inline prose integer metric immediately following a label (e.g. `실패 리소스 12건`,
/// `활성 인시던트: 5건`, `failed resources: 12`, `active incidents: 5`), ignoring Markdown tables
/// and guarding against negation/ordinal false positives (e.g. `실패 리소스 없이 총 244건`, `실패 리소스 1번 항목`).
pub(super) fn extract_prose_metric(text: &str, labels: &[&str]) -> Option<i64> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('|') {
            continue;
        }
        let low = trimmed.replace('*', "").to_ascii_lowercase();
        for lbl in labels {
            let lbl_low = lbl.to_ascii_lowercase();
            if let Some(pos) = low.find(&lbl_low) {
                let tail: String = low[pos + lbl_low.len()..].chars().take(28).collect();
                let clean_tail = tail.trim_start_matches([':', ' ', '은', '는', '이', '가', '총', '약']);
                let prefix_before_digit: String = clean_tail
                    .chars()
                    .take_while(|c| !c.is_ascii_digit())
                    .collect();
                let leading_non_digits = prefix_before_digit.chars().count();
                // Reject when negation/exclusion precedes the number (e.g. "실패 리소스 없이 총 244건")
                let has_neg_before_digit = ["없", "제외", "이외", "not ", "no ", "without", "except"]
                    .iter()
                    .any(|n| prefix_before_digit.contains(n));
                if leading_non_digits <= 6 && !has_neg_before_digit {
                    let after_prefix = &clean_tail[prefix_before_digit.len()..];
                    let num_span_len = after_prefix
                        .bytes()
                        .take_while(|b| b.is_ascii_digit() || *b == b',')
                        .count();
                    let unit_tail = after_prefix[num_span_len..].trim_start();
                    // Reject ordinals/durations like "1번", "2번째", "7일", "24시간"
                    let is_ordinal_or_duration = [
                        "번", "번째", "일", "시간", "분", "초", "st", "nd", "rd", "th", "day", "hour",
                    ]
                    .iter()
                    .any(|u| unit_tail.starts_with(u));
                    // "failed resources as of 2026-12-26" states a date, not a count.
                    let is_date = unit_tail.starts_with('년')
                        || unit_tail
                            .strip_prefix('-')
                            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
                    if !is_ordinal_or_duration && !is_date {
                        if let Some(n) = parse_leading_int(clean_tail) {
                            return Some(n);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Parse an integer metric from Markdown table rows (`| <label> | <value> |`), including
/// aligned slash-compound cells like `| 실패 리소스 / 중지 | 12 / 47 |`.
pub(super) fn extract_markdown_table_metric(text: &str, labels: &[&str]) -> Option<i64> {
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = trimmed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cells.len() < 2 {
            continue;
        }
        let col0_lc = cells[0].replace('*', "").to_ascii_lowercase();
        let names_label = |lbl: &&str| {
            col0_lc
                .split_once(&lbl.to_ascii_lowercase())
                .is_some_and(|(_, rest)| !narrower_noun_follows(rest))
        };
        if labels.iter().any(|lbl| names_label(lbl)) {
            if cells[1].contains('/') {
                let label_parts: Vec<&str> = col0_lc.split('/').map(str::trim).collect();
                let val_parts: Vec<&str> = cells[1].split('/').map(str::trim).collect();
                if label_parts.len() == val_parts.len() {
                    if let Some(idx) = label_parts
                        .iter()
                        .position(|lp| labels.iter().any(|lbl| lp.contains(&lbl.to_ascii_lowercase())))
                    {
                        if let Some(n) = parse_leading_int(val_parts[idx]) {
                            return Some(n);
                        }
                    }
                }
                continue;
            }
            // A row such as "열린 인시던트 관측 시각 | 2026년 12월 26일" states a date, not a count.
            if starts_with_date(cells[1]) {
                continue;
            }
            if let Some(n) = parse_leading_int(cells[1]) {
                return Some(n);
            }
        }
    }
    None
}

fn starts_with_date(cell: &str) -> bool {
    let text = cell.trim_start_matches(['*', '`', ' ']);
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let mut rest = text[digits..].chars();
    digits == 4
        && match rest.next() {
            Some('년') => true,
            Some('-' | '.' | '/') => rest.next().is_some_and(|c| c.is_ascii_digit()),
            _ => false,
        }
}

/// Detect contradictory timestamps where a UTC `Z` suffix is immediately labeled as `KST`
/// (e.g. `2026-12-04T02:00:00Z KST`, `2026-12-04T02:00:00Z (KST)`, `2026-12-04T02:00:00Z(KST)`).
pub(super) fn has_utc_z_labeled_as_kst(text: &str) -> bool {
    let bytes = text.as_bytes();
    for i in 0..bytes.len().saturating_sub(4) {
        if bytes[i].is_ascii_digit() && bytes[i + 1] == b'Z' {
            let rest = &text[i + 2..];
            let trimmed = rest.trim_start_matches([' ', '(']);
            if trimmed.get(..3).is_some_and(|label| label.eq_ignore_ascii_case("kst")) {
                return true;
            }
        }
    }
    false
}

/// Extract the leading 4-digit year (`20xx`) from a snapshot string like `2026-12-04 ...` or `2026년 ...`.
pub(super) fn extract_leading_iso_year(s: &str) -> Option<u32> {
    let bytes = s.as_bytes();
    for w in bytes.windows(4) {
        if w.iter().all(u8::is_ascii_digit) {
            if let Ok(yr_str) = std::str::from_utf8(w) {
                if let Ok(yr) = yr_str.parse::<u32>() {
                    if (2020..=2100).contains(&yr) {
                        return Some(yr);
                    }
                }
            }
        }
    }
    None
}

/// Find an ISO date (`YYYY-MM-DD`) in observed-fact prose whose year exceeds `snapshot_year + 1`.
pub(super) fn find_implausible_future_iso_year(text: &str, snapshot_year: u32) -> Option<u32> {
    let bytes = text.as_bytes();
    for w in bytes.windows(10) {
        if w[0..4].iter().all(u8::is_ascii_digit)
            && w[4] == b'-'
            && w[5..7].iter().all(u8::is_ascii_digit)
            && w[7] == b'-'
            && w[8..10].iter().all(u8::is_ascii_digit)
        {
            if let Ok(yr_str) = std::str::from_utf8(&w[0..4]) {
                if let Ok(yr) = yr_str.parse::<u32>() {
                    if yr > snapshot_year + 1 && yr <= 2100 {
                        return Some(yr);
                    }
                }
            }
        }
    }
    None
}

pub(super) fn parse_leading_int(raw: &str) -> Option<i64> {
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            // Skip digits embedded inside identifiers like `rg-vm-wus2` or `v2`
            let preceded_by_ident = i > 0
                && (chars[i - 1].is_ascii_alphabetic()
                    || chars[i - 1] == '-'
                    || chars[i - 1] == '_');
            if preceded_by_ident {
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '-') {
                    i += 1;
                }
                continue;
            }
            let mut num_str = String::new();
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == ',') {
                if chars[i].is_ascii_digit() {
                    num_str.push(chars[i]);
                }
                i += 1;
            }
            if let Ok(n) = num_str.parse::<i64>() {
                return Some(n);
            }
        } else {
            i += 1;
        }
    }
    None
}
