//! Submodule `security_csaf_catalog_p1` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;


#[derive(Clone, Debug, Default)]
pub struct CodeSecurityCatalogCache {
    pub lenses: Vec<UnknownVulnLensEntry>,
    pub lens_languages: Vec<String>,
    pub lens_quorum: u64,
    pub lens_limits: BTreeMap<String, String>,
    pub analysis_components: Vec<AnalysisComponentEntry>,
    pub analysis_rule_files: Vec<String>,
    pub proof_harnesses: Vec<String>,
    pub policy_docs: Vec<SecurityPolicyDocSummary>,
    pub loaded_at_unix: u64,
}

#[derive(Clone, Debug)]
pub(super) struct FilteredCvePage {
    pub(super) total_filtered: usize,
    pub(super) items: Vec<Value>,
}

pub(super) const MAX_CATALOG_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const MAX_MSRC_SHARDS: usize = 64;
pub(super) const MAX_RUNTIME_CVE_ROWS: usize = 200;

pub(super) static MSRC_CSAF_CACHE: OnceLock<MsrcCsafCatalogCache> = OnceLock::new();
pub(super) static CODE_SECURITY_CACHE: OnceLock<CodeSecurityCatalogCache> = OnceLock::new();

pub(super) fn read_catalog_file_bounded(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_CATALOG_FILE_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

pub(super) fn encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(char::from(b));
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

pub(super) fn sanitize_https_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") && !trimmed.chars().any(char::is_control) {
        trimmed.to_string()
    } else {
        String::new()
    }
}

pub(super) fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(super) async fn load_msrc_csaf_catalog_async() -> &'static MsrcCsafCatalogCache {
    if let Some(cached) = MSRC_CSAF_CACHE.get() {
        return cached;
    }
    tokio::task::spawn_blocking(load_msrc_csaf_catalog_cached)
        .await
        .unwrap_or_else(|_| load_msrc_csaf_catalog_cached())
}

pub(super) async fn load_code_security_governance_async() -> &'static CodeSecurityCatalogCache {
    if let Some(cached) = CODE_SECURITY_CACHE.get() {
        return cached;
    }
    tokio::task::spawn_blocking(load_code_security_governance_cached)
        .await
        .unwrap_or_else(|_| load_code_security_governance_cached())
}

pub(super) fn resolve_rule_catalog_root() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        let direct = cwd.join("rule-catalog");
        if direct.is_dir() {
            return Some(direct);
        }
        if let Some(parent) = cwd.parent() {
            let up = parent.join("rule-catalog");
            if up.is_dir() {
                return Some(up);
            }
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    if let Some(repo) = manifest.parent() {
        let rc = repo.join("rule-catalog");
        if rc.is_dir() {
            return Some(rc);
        }
    }
    None
}

pub(super) fn classify_cve_priority_and_sla(
    severity: &str,
    exploit_status: &str,
    publicly_disclosed: bool,
    cvss: f64,
) -> (&'static str, &'static str, &'static str) {
    let sev = severity.trim().to_ascii_lowercase();
    let exp = exploit_status.trim().to_ascii_lowercase();
    if exp == "exploited" {
        ("P0", "immediate_24h", "24시간 긴급 조치 (KEV)")
    } else if publicly_disclosed || sev == "critical" || cvss >= 9.0 {
        ("P1", "urgent_72h", "72시간 우선 조치")
    } else if exp == "exploitation_more_likely" || sev == "high" || cvss >= 7.0 {
        ("P2", "high_14d", "14일 이내 조치")
    } else if sev == "medium" || cvss >= 4.0 {
        ("P3", "standard_30d", "30일 표준 조치")
    } else {
        ("P3", "monitor_90d", "90일 정기 모니터링")
    }
}

pub(super) fn severity_sort_rank(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "low" => 3,
        _ => 4,
    }
}

pub(super) fn exploit_sort_rank(exploit: &str, publicly_disclosed: bool) -> u8 {
    match exploit.trim().to_ascii_lowercase().as_str() {
        "exploited" => 0,
        "exploitation_more_likely" => 1,
        _ if publicly_disclosed => 2,
        "exploitation_less_likely" => 3,
        "exploitation_unlikely" => 4,
        _ => 5,
    }
}

#[must_use]
pub fn load_msrc_csaf_catalog_cached() -> &'static MsrcCsafCatalogCache {
    MSRC_CSAF_CACHE.get_or_init(build_msrc_csaf_catalog)
}

pub(super) fn build_msrc_csaf_catalog() -> MsrcCsafCatalogCache {
    let Some(rc_root) = resolve_rule_catalog_root() else {
        return MsrcCsafCatalogCache::default();
    };
    let msrc_dir = rc_root.join("collected").join("msrc-csaf");
    let manifest_path = msrc_dir.join("crosswalk.json");
    let Some(raw_manifest) = read_catalog_file_bounded(&manifest_path) else {
        return MsrcCsafCatalogCache::default();
    };
    let Ok(manifest) = serde_json::from_str::<Value>(&raw_manifest) else {
        return MsrcCsafCatalogCache::default();
    };

    let source_revision = manifest
        .get("source_revision")
        .and_then(Value::as_str)
        .unwrap_or("msrc-csaf")
        .to_string();
    let advisories_digest = manifest
        .get("advisories_digest")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let crosswalk_digest = manifest
        .get("crosswalk_digest")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut product_map: HashMap<String, MsrcProductRef> = HashMap::new();
    if let Some(pms) = manifest.get("product_mappings").and_then(Value::as_array) {
        for pm in pms {
            let pid = pm
                .get("product_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if pid.is_empty() {
                continue;
            }
            let pname = pm
                .get("product_name")
                .and_then(Value::as_str)
                .unwrap_or(&pid)
                .trim()
                .to_string();
            let mut rtypes: Vec<String> = pm
                .get("canonical_resource_types")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            if rtypes.is_empty() {
                if let Some(single) = pm.get("canonical_resource_type").and_then(Value::as_str) {
                    if !single.is_empty() {
                        rtypes.push(single.to_string());
                    }
                }
            }
            product_map.insert(
                pid.clone(),
                MsrcProductRef {
                    product_id: pid,
                    product_name: pname,
                    canonical_resource_types: rtypes,
                },
            );
        }
    }

    let shards_dir = msrc_dir.join("shards");
    let mut shard_paths: Vec<PathBuf> = fs::read_dir(&shards_dir)
        .ok()
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
                .collect()
        })
        .unwrap_or_default();
    shard_paths.sort();
    shard_paths.truncate(MAX_MSRC_SHARDS);

    let mut total_advisories = 0usize;
    let mut seen_cves: HashSet<String> = HashSet::new();
    let mut cves: Vec<MsrcCveEntry> = Vec::with_capacity(9_200);

    for sp in shard_paths {
        let Some(raw_shard) = read_catalog_file_bounded(&sp) else {
            continue;
        };
        let Ok(shard_val) = serde_json::from_str::<Value>(&raw_shard) else {
            continue;
        };
        let advisories_opt = shard_val
            .get("advisories")
            .and_then(Value::as_array)
            .or_else(|| shard_val.as_array());
        let Some(advisories) = advisories_opt else {
            continue;
        };
        total_advisories += advisories.len();
        for adv in advisories {
            let tracking_id = adv
                .get("tracking_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let adv_title = adv
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let release_date = adv
                .get("current_release_date")
                .or_else(|| adv.get("initial_release_date"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let adv_url = adv
                .get("source_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let sig_ok = adv
                .get("signature_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let mut local_products: HashMap<String, String> = HashMap::new();
            if let Some(prods) = adv.get("products").and_then(Value::as_array) {
                for p in prods {
                    if let Some(pid) = p.get("product_id").and_then(Value::as_str) {
                        let name = p
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(pid)
                            .to_string();
                        local_products.insert(pid.to_string(), name);
                    }
                }
            }

            let Some(vulns) = adv.get("vulnerabilities").and_then(Value::as_array) else {
                continue;
            };
            for v in vulns {
                let cve_id = v
                    .get("cve_id")
                    .or_else(|| v.get("cve"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                if cve_id.is_empty() || !seen_cves.insert(cve_id.clone()) {
                    continue;
                }
                let title = v
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&adv_title)
                    .to_string();
                let cvss_base = v
                    .get("cvss_base_score")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let cvss_temp = v
                    .get("cvss_temporal_score")
                    .and_then(Value::as_f64)
                    .unwrap_or(cvss_base);
                let cvss_vector = v
                    .get("cvss_vector")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let severity = v
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        if cvss_base >= 9.0 {
                            "critical"
                        } else if cvss_base >= 7.0 {
                            "high"
                        } else if cvss_base >= 4.0 {
                            "medium"
                        } else {
                            "low"
                        }
                    })
                    .to_ascii_lowercase();
                let exploit_status = v
                    .get("exploit_status")
                    .and_then(Value::as_str)
                    .unwrap_or("unproven")
                    .to_ascii_lowercase();
                let publicly_disclosed = v
                    .get("publicly_disclosed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let (priority_tier, kev_sla_tier, kev_sla_ko) =
                    classify_cve_priority_and_sla(&severity, &exploit_status, publicly_disclosed, cvss_base);

                let affected_ids: Vec<String> = v
                    .get("known_affected_product_ids")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();

                let mut primary_product_name = String::new();
                let mut canonical_rtypes: Vec<String> = Vec::new();
                for pid in &affected_ids {
                    if let Some(pm) = product_map.get(pid) {
                        if primary_product_name.is_empty() {
                            primary_product_name = pm.product_name.clone();
                        }
                        for rt in &pm.canonical_resource_types {
                            if !canonical_rtypes.contains(rt) {
                                canonical_rtypes.push(rt.clone());
                            }
                        }
                    } else if primary_product_name.is_empty() {
                        if let Some(lp) = local_products.get(pid) {
                            primary_product_name = lp.clone();
                        }
                    }
                }

                let mut remediation_summary = String::new();
                let mut recommended_actions: Vec<String> = Vec::new();
                let mut vuln_url = adv_url.clone();
                if let Some(rems) = v.get("remediations").and_then(Value::as_array) {
                    for rem in rems {
                        if remediation_summary.is_empty() {
                            if let Some(det) = rem.get("details").and_then(Value::as_str) {
                                remediation_summary = det.trim().to_string();
                            }
                        }
                        if let Some(act) = rem.get("recommended_action_type").and_then(Value::as_str) {
                            let s = act.trim().to_string();
                            if !s.is_empty() && !recommended_actions.contains(&s) {
                                recommended_actions.push(s);
                            }
                        }
                        if let Some(u) = rem.get("url").and_then(Value::as_str) {
                            if !u.trim().is_empty() {
                                vuln_url = u.trim().to_string();
                            }
                        }
                    }
                }

                let search_blob = format!(
                    "{} {} {} {} {} {}",
                    cve_id,
                    tracking_id,
                    title,
                    primary_product_name,
                    severity,
                    exploit_status
                )
                .to_ascii_lowercase();

                cves.push(MsrcCveEntry {
                    cve_id,
                    tracking_id: tracking_id.clone(),
                    title,
                    severity,
                    cvss_base_score: cvss_base,
                    cvss_temporal_score: cvss_temp,
                    cvss_vector,
                    exploit_status,
                    publicly_disclosed,
                    priority_tier: priority_tier.to_string(),
                    kev_sla_tier: kev_sla_tier.to_string(),
                    kev_sla_ko: kev_sla_ko.to_string(),
                    release_date: release_date.clone(),
                    source_url: vuln_url,
                    signature_verified: sig_ok,
                    affected_product_ids: affected_ids,
                    primary_product_name,
                    canonical_resource_types: canonical_rtypes,
                    remediation_summary,
                    recommended_actions,
                    search_blob,
                });
            }
        }
    }

    cves.sort_by(|a, b| {
        exploit_sort_rank(&a.exploit_status, a.publicly_disclosed)
            .cmp(&exploit_sort_rank(&b.exploit_status, b.publicly_disclosed))
            .then_with(|| severity_sort_rank(&a.severity).cmp(&severity_sort_rank(&b.severity)))
            .then_with(|| {
                b.cvss_base_score
                    .partial_cmp(&a.cvss_base_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| b.cve_id.cmp(&a.cve_id))
    });

    let mut exploited_count = 0usize;
    let mut publicly_disclosed_count = 0usize;
    let mut critical_count = 0usize;
    let mut high_count = 0usize;
    let mut medium_count = 0usize;
    let mut low_count = 0usize;
    for c in &cves {
        if c.exploit_status == "exploited" {
            exploited_count += 1;
        }
        if c.publicly_disclosed {
            publicly_disclosed_count += 1;
        }
        match c.severity.as_str() {
            "critical" => critical_count += 1,
            "high" => high_count += 1,
            "medium" => medium_count += 1,
            _ => low_count += 1,
        }
    }

    MsrcCsafCatalogCache {
        source_revision,
        advisories_digest,
        crosswalk_digest,
        total_advisories,
        product_mapping_count: product_map.len(),
        exploited_count,
        publicly_disclosed_count,
        critical_count,
        high_count,
        medium_count,
        low_count,
        loaded_at_unix: now_unix_secs(),
        cves,
    }
}

pub(super) fn lens_title_ko(lens_id: &str) -> &'static str {
    match lens_id {
        "missing-authorization" => "인가 누락 · 객체 권한 우회 (IDOR/BOLA)",
        "authentication-bypass" => "인증 우회 · 토큰/세션 검증 누락",
        "sql-injection" => "SQL 인젝션 · 비바인딩 쿼리 조합",
        "command-injection" => "OS 명령어 인젝션 · 셸 호출 오염",
        "path-traversal" => "경로 순회 · 임의 파일 읽기/쓰기",
        "server-side-request-forgery" => "서버 측 요청 위조 (SSRF · 메타데이터 노출)",
        "unsafe-deserialization" => "안전하지 않은 역직렬화 · 임의 코드 실행",
        "memory-safety" => "메모리 안전성 · 버퍼/UAF/널 역참조 (C/C++/Rust/Zig)",
        "xml-external-entity" => "XML 외부 엔티티 주입 (XXE)",
        "weak-cryptography" => "취약 암호 알고리즘 · 안전하지 않은 난수/서명",
        _ => "사전 보안 점검 항목",
    }
}

pub(super) fn parse_inline_yaml_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        inner
            .split(',')
            .map(|x| x.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|x| !x.is_empty())
            .collect()
    } else {
        Vec::new()
    }
}

pub(super) fn strip_yaml_quotes(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_string()
}

pub(super) fn parse_lenses_yaml(
    content: &str,
) -> (
    Vec<UnknownVulnLensEntry>,
    Vec<String>,
    u64,
    BTreeMap<String, String>,
) {
    let mut lenses: Vec<UnknownVulnLensEntry> = Vec::new();
    let mut global_langs: Vec<String> = Vec::new();
    let mut quorum: u64 = 2;
    let mut lens_limits: BTreeMap<String, String> = BTreeMap::new();

    let mut section = "";
    let mut current_id = String::new();
    let mut current_wc = String::new();
    let mut current_cwes: Vec<String> = Vec::new();
    let mut current_langs: Vec<String> = Vec::new();
    let mut current_sinks: usize = 0;
    let mut current_focus = String::new();
    let mut sub_field = "";

    let flush = |lenses: &mut Vec<UnknownVulnLensEntry>,
                 id: &mut String,
                 wc: &mut String,
                 cwes: &mut Vec<String>,
                 langs: &mut Vec<String>,
                 sinks: &mut usize,
                 focus: &mut String,
                 q: u64| {
        if !id.is_empty() {
            lenses.push(UnknownVulnLensEntry {
                id: id.clone(),
                title_ko: lens_title_ko(id).to_string(),
                weakness_class: if wc.is_empty() {
                    id.replace('-', "_")
                } else {
                    wc.clone()
                },
                cwes: cwes.clone(),
                languages: langs.clone(),
                sink_hint_count: *sinks,
                focus: focus.trim().to_string(),
                quorum: q,
                mode: "shadow".to_string(),
            });
            id.clear();
            wc.clear();
            cwes.clear();
            langs.clear();
            *sinks = 0;
            focus.clear();
        }
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            if section == "lenses" {
                flush(
                    &mut lenses,
                    &mut current_id,
                    &mut current_wc,
                    &mut current_cwes,
                    &mut current_langs,
                    &mut current_sinks,
                    &mut current_focus,
                    quorum,
                );
            }
            if trimmed.starts_with("languages:") {
                section = "languages";
            } else if trimmed.starts_with("limits:") {
                section = "limits";
            } else if trimmed.starts_with("lenses:") {
                section = "lenses";
            } else {
                section = "";
            }
            sub_field = "";
            continue;
        }

        if section == "limits" {
            if let Some((lk, lv)) = trimmed.split_once(':') {
                let lkey = lk.trim().to_string();
                let lval = strip_yaml_quotes(lv);
                if lkey == "quorum" {
                    if let Ok(parsed) = lval.parse::<u64>() {
                        quorum = parsed.max(1);
                    }
                }
                if !lkey.is_empty() && !lval.is_empty() {
                    lens_limits.insert(lkey, lval);
                }
            }
            continue;
        }
        if section == "languages" && indent == 2 && trimmed.ends_with(':') {
            let lang = trimmed.trim_end_matches(':').trim().to_string();
            if !lang.is_empty() && !global_langs.contains(&lang) {
                global_langs.push(lang);
            }
            continue;
        }
        if section == "lenses" {
            if indent == 2 && trimmed.ends_with(':') && !trimmed.starts_with('-') {
                flush(
                    &mut lenses,
                    &mut current_id,
                    &mut current_wc,
                    &mut current_cwes,
                    &mut current_langs,
                    &mut current_sinks,
                    &mut current_focus,
                    quorum,
                );
                current_id = trimmed.trim_end_matches(':').trim().to_string();
                sub_field = "";
            } else if indent == 4 && !trimmed.starts_with('-') {
                if let Some((k, rest)) = trimmed.split_once(':') {
                    let key = k.trim();
                    let val = rest.trim();
                    sub_field = match key {
                        "weakness_class" => {
                            current_wc = strip_yaml_quotes(val);
                            ""
                        }
                        "cwe" => {
                            let parsed = parse_inline_yaml_list(val);
                            for c in parsed {
                                current_cwes.push(if c.starts_with("CWE-") {
                                    c
                                } else {
                                    format!("CWE-{c}")
                                });
                            }
                            "cwe"
                        }
                        "languages" => {
                            current_langs.extend(parse_inline_yaml_list(val));
                            "languages"
                        }
                        "sink_hints" => "sink_hints",
                        "focus" => {
                            if !val.is_empty() && val != ">" && val != "|" && val != ">-" {
                                current_focus.push_str(&strip_yaml_quotes(val));
                            }
                            "focus"
                        }
                        _ => "",
                    };
                }
            } else if indent >= 6 {
                if sub_field == "sink_hints" && trimmed.starts_with('-') {
                    current_sinks += 1;
                } else if sub_field == "cwe" && trimmed.starts_with('-') {
                    let c = strip_yaml_quotes(trimmed.trim_start_matches('-'));
                    if !c.is_empty() {
                        current_cwes.push(if c.starts_with("CWE-") {
                            c
                        } else {
                            format!("CWE-{c}")
                        });
                    }
                } else if sub_field == "languages" && trimmed.starts_with('-') {
                    let l = strip_yaml_quotes(trimmed.trim_start_matches('-'));
                    if !l.is_empty() {
                        current_langs.push(l);
                    }
                } else if sub_field == "focus" {
                    if !current_focus.is_empty() {
                        current_focus.push(' ');
                    }
                    current_focus.push_str(trimmed);
                }
            }
        }
    }
    flush(
        &mut lenses,
        &mut current_id,
        &mut current_wc,
        &mut current_cwes,
        &mut current_langs,
        &mut current_sinks,
        &mut current_focus,
        quorum,
    );
    (lenses, global_langs, quorum, lens_limits)
}

pub(super) fn parse_analysis_components_yaml(content: &str) -> Vec<AnalysisComponentEntry> {
    let mut out = Vec::new();
    let mut cur: Option<AnalysisComponentEntry> = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- id:") {
            if let Some(prev) = cur.take() {
                out.push(prev);
            }
            cur = Some(AnalysisComponentEntry {
                id: strip_yaml_quotes(rest),
                version: String::new(),
                purpose: String::new(),
                status: String::new(),
                license: String::new(),
                integration: String::new(),
            });
        } else if let Some(entry) = cur.as_mut() {
            if let Some((k, v)) = trimmed.split_once(':') {
                let val = strip_yaml_quotes(v);
                match k.trim() {
                    "version" => entry.version = val,
                    "purpose" => entry.purpose = val,
                    "status" => entry.status = val,
                    "license" => entry.license = val,
                    "integration" => entry.integration = val,
                    _ => {}
                }
            }
        }
    }
    if let Some(prev) = cur {
        out.push(prev);
    }
    out
}

pub(super) fn summarize_policy_yaml(
    dir: &Path,
    file: &str,
    default_id: &str,
    title_ko: &str,
    summary_ko: &str,
) -> Option<SecurityPolicyDocSummary> {
    let raw = read_catalog_file_bounded(&dir.join(file))?;
    let mut id = default_id.to_string();
    let mut version = "1.0.0".to_string();
    let mut item_count = 0usize;
    for line in raw.lines() {
        let tr = line.trim();
        if let Some(v) = tr
            .strip_prefix("policy_id:")
            .or_else(|| tr.strip_prefix("rubric_id:"))
            .or_else(|| tr.strip_prefix("catalog_id:"))
        {
            id = strip_yaml_quotes(v);
        } else if let Some(v) = tr.strip_prefix("version:") {
            version = strip_yaml_quotes(v);
        } else if tr.starts_with("- id:") || tr.starts_with("- name:") || tr.starts_with("- band:") {
            item_count += 1;
        } else if (line.starts_with("  ") && !line.starts_with("    "))
            && tr.ends_with(':')
            && !tr.starts_with('-')
            && !tr.starts_with('#')
        {
            item_count += 1;
        }
    }
    Some(SecurityPolicyDocSummary {
        id,
        title_ko: title_ko.to_string(),
        file: format!("rule-catalog/code-security/{file}"),
        version,
        item_count: item_count.max(1),
        summary_ko: summary_ko.to_string(),
    })
}

#[must_use]
pub fn load_code_security_governance_cached() -> &'static CodeSecurityCatalogCache {
    CODE_SECURITY_CACHE.get_or_init(build_code_security_governance_cache)
}

pub(super) fn build_code_security_governance_cache() -> CodeSecurityCatalogCache {
    let Some(rc_root) = resolve_rule_catalog_root() else {
        return CodeSecurityCatalogCache::default();
    };
    let cs_dir = rc_root.join("code-security");
    if !cs_dir.is_dir() {
        return CodeSecurityCatalogCache::default();
    }

    let (lenses, lens_languages, lens_quorum, lens_limits) =
        read_catalog_file_bounded(&cs_dir.join("lenses.yaml"))
            .map(|s| parse_lenses_yaml(&s))
            .unwrap_or_else(|| (Vec::new(), Vec::new(), 2, BTreeMap::new()));

    let analysis_components = read_catalog_file_bounded(&cs_dir.join("analysis-components.yaml"))
        .map(|s| parse_analysis_components_yaml(&s))
        .unwrap_or_default();

    let mut analysis_rule_files: Vec<String> = fs::read_dir(cs_dir.join("analysis-rules"))
        .ok()
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(".yaml") || n.ends_with(".yml"))
                .collect()
        })
        .unwrap_or_default();
    analysis_rule_files.sort();

    let mut proof_harnesses: Vec<String> = fs::read_dir(cs_dir.join("prove"))
        .ok()
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    proof_harnesses.sort();

    let mut policy_docs = Vec::new();
    for (file, did, title, desc) in [
        (
            "severity-rubric.yaml",
            "fdai.code-security.severity-rubric",
            "심각도 결정 기준표 (Severity Rubric)",
            "영향도·공격 벡터·복잡도·권한 요건·사용자 개입 페널티로 결정론적 심각도 상/하한 산정",
        ),
        (
            "priority-policy.yaml",
            "fdai.code-security.priority-policy",
            "우선순위 · KEV/EPSS 조치 기한 정책",
            "KEV 악용 여부·외부 노출도·신뢰도 계단을 결합해 P0~P3 조치 기한을 결정론적으로 배정",
        ),
        (
            "weakness-classes.yaml",
            "fdai.code-security.weakness-classes",
            "약점 분류 · CWE 표준 매핑 카탈로그",
            "CWE 계통별 약점 클래스와 검증기·입증 하네스 적용 범위를 정의",
        ),
        (
            "remediation-policy.yaml",
            "fdai.code-security.remediation-policy",
            "자동 수정 경계 · 금지 경로 보안 정책",
            "패치 제안 시 수정 금지 경로·허용 변경 한도·필수 테스트 단언문 검증 규칙 정의",
        ),
    ] {
        if let Some(doc) = summarize_policy_yaml(&cs_dir, file, did, title, desc) {
            policy_docs.push(doc);
        }
    }

    CodeSecurityCatalogCache {
        lenses,
        lens_languages,
        lens_quorum,
        lens_limits,
        analysis_components,
        analysis_rule_files,
        proof_harnesses,
        policy_docs,
        loaded_at_unix: now_unix_secs(),
    }
}

pub(super) async fn fetch_msrc_projection_and_runtime_cves(db: &DbHandle) -> (i64, HashSet<String>, bool) {
    let proj_sql = "SELECT COALESCE(jsonb_array_length(value->'controls'), 0) \
        FROM state_kv WHERE key = 'operator-projection:workflow:msrc-csaf.list' LIMIT 1";
    let runtime_cve_sql = "SELECT COALESCE((sk.value->'issues')::text, '[]') \
        FROM state_kv sk \
        WHERE sk.key LIKE 'runtime:code-security-issues:%' \
          AND sk.key NOT LIKE '%:artifacts%' \
        LIMIT 32";
    let (proj_res, rt_res) = tokio::join!(
        db.query_single_readonly(proj_sql),
        db.query_single_readonly(runtime_cve_sql),
    );
    let db_ok = proj_res.is_ok() || rt_res.is_ok();
    let proj_cnt = proj_res
        .ok()
        .and_then(|q| q.rows.first().and_then(|r| cell_i64(r, 0)))
        .unwrap_or(0);
    let mut rt_set = HashSet::new();
    if let Ok(q) = rt_res {
        for row in &q.rows {
            if let Ok(Value::Array(issues)) = serde_json::from_str::<Value>(&cell_str(row, 0)) {
                for iss in issues {
                    if let Some(advs) = iss.get("advisory_ids").and_then(Value::as_array) {
                        for a in advs {
                            if let Some(raw) = a.as_str() {
                                let cid = raw.trim().to_ascii_uppercase();
                                if cid.starts_with("CVE-") {
                                    rt_set.insert(cid);
                                    if rt_set.len() >= 5000 {
                                        return (proj_cnt, rt_set, db_ok);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    (proj_cnt, rt_set, db_ok)
}

pub(super) fn humanize_msrc_title_ko(raw_title: &str, primary_product: &str) -> String {
    let trimmed = raw_title.trim();
    if trimmed.is_empty() || trimmed.to_ascii_uppercase().starts_with("CVE-") {
        if !primary_product.trim().is_empty() {
            return format!("{} 보안 취약점", primary_product.trim());
        }
        return "보안 취약점 권고".to_string();
    }
    let mut s = trimmed.to_string();
    for (en, ko) in [
        ("Remote Code Execution Vulnerability", "원격 코드 실행(RCE) 취약점"),
        ("Elevation of Privilege Vulnerability", "권한 상승(EoP) 취약점"),
        ("Privilege Escalation Vulnerability", "권한 상승(EoP) 취약점"),
        ("Security Feature Bypass Vulnerability", "보안 기능 우회 취약점"),
        ("Information Disclosure Vulnerability", "민감 정보 노출 취약점"),
        ("Denial of Service Vulnerability", "서비스 거부(DoS) 취약점"),
        ("Spoofing Vulnerability", "스푸핑(위장) 취약점"),
        ("Tampering Vulnerability", "데이터 변조 취약점"),
        ("Memory Corruption Vulnerability", "메모리 손상 취약점"),
        ("Cross-site Scripting Vulnerability", "크로스 사이트 스크립팅(XSS) 취약점"),
        ("Cross-Site Scripting Vulnerability", "크로스 사이트 스크립팅(XSS) 취약점"),
        ("SQL Injection Vulnerability", "SQL 인젝션 취약점"),
        ("Command Injection Vulnerability", "명령어 인젝션 취약점"),
        ("Path Traversal Vulnerability", "경로 순회 취약점"),
        ("Buffer Overflow Vulnerability", "버퍼 오버플로 취약점"),
        ("Use After Free Vulnerability", "메모리 해제 후 재사용(UAF) 취약점"),
        ("Authentication Bypass Vulnerability", "인증 우회 취약점"),
        ("Legacy TLS Downgrade", "레거시 TLS 다운그레이드 취약점"),
        ("Elevation of Privilege", "권한 상승(EoP) 취약점"),
        ("Remote Code Execution", "원격 코드 실행(RCE) 취약점"),
        ("Security Feature Bypass", "보안 기능 우회 취약점"),
        ("Information Disclosure", "민감 정보 노출 취약점"),
        ("Denial of Service", "서비스 거부(DoS) 취약점"),
        ("Node Image", "노드 이미지"),
        ("Vulnerability", "보안 취약점"),
    ] {
        if s.contains(en) {
            s = s.replace(en, ko);
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn weakness_class_label_ko(wc: &str) -> &'static str {
    match wc.trim().to_ascii_lowercase().as_str() {
        "vulnerable_dependency" | "dependency" | "sca" => "취약 종속성 보안 취약점",
        "sql_injection" => "SQL 인젝션 취약점",
        "command_injection" => "명령어 인젝션 취약점",
        "missing_authorization" => "인가 누락 · 권한 우회 취약점",
        "authentication_bypass" => "인증 우회 취약점",
        "path_traversal" => "경로 순회 취약점",
        "server_side_request_forgery" | "ssrf" => "서버 측 요청 위조(SSRF) 취약점",
        "unsafe_deserialization" => "안전하지 않은 역직렬화 취약점",
        "memory_safety" => "메모리 안전성 취약점",
        "xml_external_entity" | "xxe" => "XML 외부 엔티티 주입(XXE) 취약점",
        "weak_cryptography" => "취약 암호 알고리즘 취약점",
        "hardcoded_secret" | "secret_exposure" => "하드코딩된 비밀정보 노출 취약점",
        "misconfiguration" | "iac_misconfiguration" => "인프라 보안 구성 오류 취약점",
        _ => "코드·패키지 보안 취약점",
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn humanize_runtime_cve_title_ko(
    cve_id: &str,
    sarif_title: &str,
    weakness_class: &str,
    pkg: &str,
    lang: &str,
    file_path: &str,
    cvss: f64,
    producer: &str,
) -> String {
    let raw = sarif_title.trim();
    let is_bare = raw.is_empty()
        || raw.eq_ignore_ascii_case(cve_id)
        || raw.to_ascii_uppercase().starts_with("CVE-")
        || raw.to_ascii_uppercase().starts_with("GHSA-")
        || raw.eq_ignore_ascii_case("vulnerable_dependency");
    if !is_bare {
        return humanize_msrc_title_ko(raw, pkg);
    }
    let wc_ko = weakness_class_label_ko(weakness_class);
    let target = if !pkg.trim().is_empty() {
        if !lang.trim().is_empty() {
            format!("{} {}", lang.trim(), pkg.trim())
        } else {
            pkg.trim().to_string()
        }
    } else if !file_path.trim().is_empty() {
        let fname = file_path.rsplit('/').next().unwrap_or(file_path.trim());
        if !lang.trim().is_empty() {
            format!("{} {fname}", lang.trim())
        } else {
            fname.to_string()
        }
    } else if !lang.trim().is_empty() {
        lang.trim().to_string()
    } else {
        "오픈소스 종속성".to_string()
    };
    let mut meta: Vec<String> = Vec::new();
    if !producer.trim().is_empty() {
        meta.push(producer.trim().to_string());
    }
    if cvss > 0.0 {
        meta.push(format!("CVSS {cvss:.1}"));
    }
    if meta.is_empty() {
        format!("{target} {wc_ko}")
    } else {
        format!("{target} {wc_ko} ({})", meta.join(" · "))
    }
}

pub(super) fn cve_entry_to_json(c: &MsrcCveEntry, runtime_detected: bool) -> Value {
    let exploit_ko = match c.exploit_status.as_str() {
        "exploited" => "실제 악용 확인 (KEV)",
        "exploitation_more_likely" => "악용 가능성 높음",
        "exploitation_less_likely" => "악용 가능성 낮음",
        "exploitation_unlikely" => "악용 가능성 희박",
        "publicly_disclosed" => "미패치 공개 CVE",
        _ => "미확인",
    };
    let sev_ko = match c.severity.as_str() {
        "critical" => "긴급",
        "high" => "높음",
        "medium" => "보통",
        _ => "낮음",
    };
    let title_ko = humanize_msrc_title_ko(&c.title, &c.primary_product_name);
    let kev_triggered = kev_alert_watermark_triggered(c.cvss_base_score, 7.0, 3_600, 60);
    json!({
        "cve_id": c.cve_id,
        "tracking_id": c.tracking_id,
        "title": title_ko,
        "title_ko": title_ko,
        "title_en": c.title,
        "severity": c.severity,
        "severity_ko": sev_ko,
        "cvss_base_score": c.cvss_base_score,
        "cvss_temporal_score": c.cvss_temporal_score,
        "cvss_vector": c.cvss_vector,
        "exploit_status": c.exploit_status,
        "exploit_status_ko": exploit_ko,
        "publicly_disclosed": c.publicly_disclosed,
        "priority_tier": c.priority_tier,
        "kev_sla_tier": c.kev_sla_tier,
        "kev_sla_ko": c.kev_sla_ko,
        "kev_watermark_alert": kev_triggered && (c.exploit_status == "exploited" || c.publicly_disclosed),
        "runtime_detected": runtime_detected,
        "release_date": c.release_date,
        "source_url": sanitize_https_url(&c.source_url),
        "signature_verified": c.signature_verified,
        "primary_product_name": c.primary_product_name,
        "affected_products": c.affected_product_ids,
        "canonical_resource_types": c.canonical_resource_types,
        "remediation_summary": c.remediation_summary,
        "recommended_actions": c.recommended_actions,
        "operations_link": format!("/operations/code-security?item={}", encode_query_component(&c.cve_id))
    })
}

pub(super) fn is_urgent_msrc_advisory(c: &MsrcCveEntry, runtime_cves: &HashSet<String>) -> bool {
    c.exploit_status == "exploited" || c.publicly_disclosed || runtime_cves.contains(&c.cve_id)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn query_msrc_cves_from_cache(
    catalog: &MsrcCsafCatalogCache,
    runtime_cves: &HashSet<String>,
    search: Option<&str>,
    severity: Option<&str>,
    exploit: Option<&str>,
    priority: Option<&str>,
    runtime_only: bool,
    limit: usize,
    offset: usize,
) -> FilteredCvePage {
    let q_low = clean_opt(search).map(str::to_ascii_lowercase);
    let sev_low = clean_opt(severity).map(str::to_ascii_lowercase);
    let exp_low = clean_opt(exploit).map(str::to_ascii_lowercase);
    let pri_up = clean_opt(priority).map(str::to_ascii_uppercase);

    let mut matched: Vec<(&MsrcCveEntry, bool)> = Vec::new();
    for c in &catalog.cves {
        let rt_hit = runtime_cves.contains(&c.cve_id);
        if runtime_only && !rt_hit {
            continue;
        }
        if let Some(ref s) = sev_low {
            if s != "all" && c.severity != *s {
                continue;
            }
        }
        if let Some(ref e) = exp_low {
            if e != "all" {
                if e == "urgent" {
                    if !is_urgent_msrc_advisory(c, runtime_cves) {
                        continue;
                    }
                } else if e == "publicly_disclosed" {
                    if !c.publicly_disclosed {
                        continue;
                    }
                } else if c.exploit_status != *e {
                    continue;
                }
            }
        }
        if let Some(ref p) = pri_up {
            if p != "ALL" && c.priority_tier != *p {
                continue;
            }
        }
        if let Some(ref q) = q_low {
            if !c.search_blob.contains(q.as_str()) {
                continue;
            }
        }
        matched.push((c, rt_hit));
    }

    // Prioritize runtime-detected CVEs at the very top while preserving catalog sort order
    matched.sort_by_key(|(_, rt_hit)| if *rt_hit { 0u8 } else { 1u8 });

    let total_filtered = matched.len();
    let items: Vec<Value> = matched
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(c, rt_hit)| cve_entry_to_json(c, rt_hit))
        .collect();

    FilteredCvePage {
        total_filtered,
        items,
    }
}

pub async fn fetch_security_cves(
    db: &DbHandle,
    search: Option<&str>,
    severity: Option<&str>,
    exploit: Option<&str>,
    priority: Option<&str>,
    runtime_only: bool,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 80, 300);
    let off = offset.unwrap_or(0).min(100_000);
    let effective = load_effective_cve_catalog_async(db).await;
    let catalog = &effective.catalog;

    let (proj_and_rt, ops_sec, onto_index, interviews) = tokio::join!(
        fetch_msrc_projection_and_runtime_cves(db),
        crate::repos::operations::fetch_security(db),
        load_governance_ontology_index(db),
        load_assessment_interviews(db),
    );
    let (msrc_proj_cnt, mut runtime_cves, rt_proj_ok) = proj_and_rt;
    let ops_sec_ok = ops_sec.get("measurement_status").and_then(Value::as_str) == Some("measured");
    let db_available = rt_proj_ok || ops_sec_ok;

    let msrc_title_by_cve: HashMap<&str, &MsrcCveEntry> = catalog
        .cves
        .iter()
        .map(|c| (c.cve_id.as_str(), c))
        .collect();

    let mut runtime_cve_rows: Vec<Value> = Vec::new();
    let mut seen_rt_cves: HashSet<String> = HashSet::new();
    if let Some(issues) = ops_sec.get("code_security_issues").and_then(Value::as_array) {
        let q_low = clean_opt(search).map(str::to_ascii_lowercase);
        for iss in issues {
            let issue_id = iss.get("issue_id").and_then(Value::as_str).unwrap_or("").to_string();
            let rule_id = iss.get("rule_id").and_then(Value::as_str).unwrap_or("").to_string();
            let weakness_class = iss
                .get("weakness_class")
                .and_then(Value::as_str)
                .unwrap_or(&rule_id)
                .to_string();
            let sarif_title = iss.get("sarif_title").and_then(Value::as_str).unwrap_or("").to_string();
            let sev = iss
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("undetermined")
                .to_ascii_lowercase();
            let conf = iss
                .get("confidence")
                .and_then(Value::as_str)
                .unwrap_or("reported")
                .to_ascii_lowercase();
            let repo = iss.get("repo").and_then(Value::as_str).unwrap_or("").to_string();
            let file_path = iss.get("file_path").and_then(Value::as_str).unwrap_or("").to_string();
            let pkg = iss.get("package").and_then(Value::as_str).unwrap_or("").to_string();
            let lang = iss.get("language").and_then(Value::as_str).unwrap_or("").to_string();
            let pri = iss.get("priority").and_then(Value::as_str).unwrap_or("P2").to_string();
            let kev = iss.get("known_exploited").and_then(Value::as_bool).unwrap_or(false);
            let cvss_val = iss.get("cvss_score").and_then(Value::as_f64).unwrap_or(0.0);
            let rationale = iss
                .get("severity_rationale")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let producer = iss
                .get("producers")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .unwrap_or("unattributed")
                .to_string();
            let cve_list: Vec<String> = iss
                .get("advisory_ids")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_ascii_uppercase)
                        .filter(|s| s.starts_with("CVE-"))
                        .collect()
                })
                .unwrap_or_default();
            for cve_id in cve_list {
                runtime_cves.insert(cve_id.clone());
                if !seen_rt_cves.insert(cve_id.clone()) {
                    continue;
                }
                let title_ko = if let Some(msrc_hit) = msrc_title_by_cve.get(cve_id.as_str()) {
                    humanize_msrc_title_ko(&msrc_hit.title, &msrc_hit.primary_product_name)
                } else {
                    humanize_runtime_cve_title_ko(
                        &cve_id,
                        &sarif_title,
                        &weakness_class,
                        &pkg,
                        &lang,
                        &file_path,
                        cvss_val,
                        &producer,
                    )
                };
                if let Some(ref q) = q_low {
                    let blob = format!(
                        "{cve_id} {title_ko} {sarif_title} {repo} {pkg} {file_path} {rule_id} {weakness_class} {lang}"
                    )
                    .to_ascii_lowercase();
                    if !blob.contains(q.as_str()) {
                        continue;
                    }
                }
                if let Some(s) = clean_opt(severity) {
                    let sl = s.to_ascii_lowercase();
                    if sl != "all" && sev != sl {
                        continue;
                    }
                }
                runtime_cve_rows.push(json!({
                    "cve_id": cve_id,
                    "issue_id": issue_id,
                    "rule_id": rule_id,
                    "weakness_class": weakness_class,
                    "title": title_ko,
                    "title_ko": title_ko,
                    "title_en": sarif_title,
                    "severity": sev,
                    "confidence": conf,
                    "repo": repo,
                    "file_path": file_path,
                    "package": pkg,
                    "language": lang,
                    "producer": producer,
                    "severity_rationale": rationale,
                    "priority": pri,
                    "known_exploited": kev,
                    "cvss_score": if cvss_val > 0.0 { json!(cvss_val) } else { Value::Null },
                    "source": "runtime-code-security",
                    "operations_link": format!("/operations/code-security?item={}", encode_query_component(&issue_id))
                }));
            }
        }
    }
    runtime_cve_rows.sort_by_key(|v| {
        (
            severity_sort_rank(v.get("severity").and_then(Value::as_str).unwrap_or("low")),
            v.get("cve_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        )
    });

    let page = query_msrc_cves_from_cache(
        catalog,
        &runtime_cves,
        search,
        severity,
        exploit,
        priority,
        runtime_only,
        lim,
        off,
    );

    let msrc_cve_ids: HashSet<&str> = catalog.cves.iter().map(|c| c.cve_id.as_str()).collect();
    let msrc_runtime_matched = catalog
        .cves
        .iter()
        .filter(|c| runtime_cves.contains(&c.cve_id))
        .count();

    // Unify runtime-detected CVEs (Trivy/OSV-Scanner) not already in MSRC CSAF so runtime_only=1 and CVE search never miss them.
    let exp_filter = clean_opt(exploit).map(str::to_ascii_lowercase);
    let pri_filter = clean_opt(priority).map(str::to_ascii_uppercase);
    let mut extra_runtime_entries: Vec<Value> = Vec::new();
    for rc in &runtime_cve_rows {
        let cid = rc.get("cve_id").and_then(Value::as_str).unwrap_or("");
        if msrc_cve_ids.contains(cid) {
            continue;
        }
        let kev = rc.get("known_exploited").and_then(Value::as_bool).unwrap_or(false);
        let exploit_st = if kev { "exploited" } else { "unproven" };
        if let Some(ref e) = exp_filter {
            if e != "all" && e != exploit_st {
                continue;
            }
        }
        let sev = rc.get("severity").and_then(Value::as_str).unwrap_or("medium");
        let cvss = rc.get("cvss_score").and_then(Value::as_f64).unwrap_or(0.0);
        let (ptier, ksla, kslako) = classify_cve_priority_and_sla(sev, exploit_st, false, cvss);
        let rc_pri = rc
            .get("priority")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(ptier)
            .to_ascii_uppercase();
        if let Some(ref p) = pri_filter {
            if p != "ALL" && rc_pri != *p {
                continue;
            }
        }
        let sev_ko = match sev {
            "critical" => "긴급",
            "high" => "높음",
            "medium" => "보통",
            "low" => "낮음",
            _ => "미분류",
        };
        let repo = rc.get("repo").and_then(Value::as_str).unwrap_or("");
        let pkg = rc.get("package").and_then(Value::as_str).unwrap_or("");
        let fpath = rc.get("file_path").and_then(Value::as_str).unwrap_or("");
        let prod_label = if !repo.is_empty() && !pkg.is_empty() {
            format!("{repo} · {pkg}")
        } else if !pkg.is_empty() {
            pkg.to_string()
        } else if !repo.is_empty() && !fpath.is_empty() {
            format!("{repo} · {fpath}")
        } else if !fpath.is_empty() {
            fpath.to_string()
        } else {
            repo.to_string()
        };
        let title_ko = rc
            .get("title_ko")
            .or_else(|| rc.get("title"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("오픈소스 종속성 보안 취약점");
        let title_en = rc.get("title_en").and_then(Value::as_str).unwrap_or("");
        let rationale = rc
            .get("severity_rationale")
            .and_then(Value::as_str)
            .unwrap_or("");
        let producer = rc.get("producer").and_then(Value::as_str).unwrap_or("Trivy");
        let rem_text = if !pkg.is_empty() {
            format!(
                "운영 코드 보안 스캔({producer})이 {repo} 저장소({fpath})의 {pkg} 패키지에서 실측 탐지했습니다.{} 최신 보안 패치 버전으로 업그레이드하고 회귀 검증하세요.",
                if rationale.is_empty() { String::new() } else { format!(" ({rationale})") }
            )
        } else {
            format!(
                "운영 코드 보안 스캔({producer})이 {repo} 저장소({fpath})에서 실측 탐지했습니다. 취약 종속성/코드를 보안 패치 버전으로 업데이트하세요."
            )
        };
        extra_runtime_entries.push(json!({
            "cve_id": cid,
            "tracking_id": rc.get("issue_id").and_then(Value::as_str).unwrap_or(""),
            "title": title_ko,
            "title_ko": title_ko,
            "title_en": title_en,
            "severity": sev,
            "severity_ko": sev_ko,
            "cvss_base_score": cvss,
            "cvss_temporal_score": cvss,
            "cvss_vector": "",
            "exploit_status": exploit_st,
            "exploit_status_ko": if kev { "실제 악용 확인 (KEV)" } else { "런타임 스캐너 탐지" },
            "publicly_disclosed": false,
            "priority_tier": rc_pri,
            "kev_sla_tier": ksla,
            "kev_sla_ko": kslako,
            "kev_watermark_alert": kev,
            "runtime_detected": true,
            "release_date": "",
            "source_url": "",
            "signature_verified": false,
            "primary_product_name": prod_label,
            "affected_products": if pkg.is_empty() { json!([]) } else { json!([pkg]) },
            "canonical_resource_types": [],
            "remediation_summary": rem_text,
            "recommended_actions": [],
            "operations_link": rc.get("operations_link").and_then(Value::as_str).unwrap_or("/operations/code-security"),
            "source": "runtime-code-security"
        }));
    }

    let extra_cnt = extra_runtime_entries.len();
    let total_filtered = extra_cnt + page.total_filtered;
    let mut combined_items: Vec<Value> = if off < extra_cnt {
        let mut out: Vec<Value> = extra_runtime_entries
            .into_iter()
            .skip(off)
            .take(lim)
            .collect();
        if out.len() < lim {
            let need = lim - out.len();
            let msrc_head = query_msrc_cves_from_cache(
                catalog,
                &runtime_cves,
                search,
                severity,
                exploit,
                priority,
                runtime_only,
                need,
                0,
            );
            out.extend(msrc_head.items);
        }
        out
    } else {
        let shifted = query_msrc_cves_from_cache(
            catalog,
            &runtime_cves,
            search,
            severity,
            exploit,
            priority,
            runtime_only,
            lim,
            off - extra_cnt,
        );
        shifted.items
    };

    let mut cve_interview_required_cnt = 0usize;
    let mut cve_auto_observed_cnt = 0usize;
    let mut cve_not_in_scope_cnt = 0usize;
    for item in &mut combined_items {
        let cve_id = item
            .get("cve_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let sev = item
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("low")
            .to_string();
        let exploit_st = item
            .get("exploit_status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let pub_disc = item
            .get("publicly_disclosed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let rt_hit = item
            .get("runtime_detected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let prod = item
            .get("primary_product_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut hints: Vec<String> = item
            .get("canonical_resource_types")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        if !prod.trim().is_empty() {
            hints.push(prod.clone());
        }
        if let Some(prods) = item.get("affected_products").and_then(Value::as_array) {
            for p in prods.iter().filter_map(Value::as_str).take(6) {
                hints.push(p.to_string());
            }
        }
        let obs_ev = build_observation_evidence_json(
            &onto_index,
            &hints,
            rt_hit,
            &[],
            &[],
            &[],
            i64::from(rt_hit),
            0,
            0,
            "fdai.pantheon.tyr",
            0,
            12,
            if rt_hit {
                None
            } else {
                Some("Azure 컨트롤 플레인만으로 게스트 OS·컨테이너 내부 패치 버전을 확정할 수 없습니다.")
            },
        );
        let obs_tier = obs_ev
            .get("observability_tier")
            .and_then(Value::as_str)
            .unwrap_or("unobservable_manual");
        if obs_tier == "auto_observed" {
            cve_auto_observed_cnt += 1;
        } else if obs_tier == "not_in_scope" {
            cve_not_in_scope_cnt += 1;
        }
        let iv_key = format!("msrc:{}", cve_id.to_ascii_uppercase());
        let interview = interviews
            .get(&iv_key)
            .or_else(|| interviews.get(&format!("cve:{}", cve_id.to_ascii_uppercase())))
            .cloned();
        let high_risk = is_high_or_critical_severity(&sev)
            || exploit_st == "exploited"
            || pub_disc;
        let needs_interview = high_risk
            && !rt_hit
            && matches!(obs_tier, "partially_observed" | "unobservable_manual")
            && interview.is_none();
        if needs_interview {
            cve_interview_required_cnt += 1;
        }
        let iv_req = if needs_interview || interview.is_some() {
            json!({
                "request_id": iv_key,
                "domain_kind": "vulnerability",
                "assessment_key": "msrc",
                "control_id": cve_id,
                "severity": sev,
                "status": if interview.is_some() { "answered" } else { "open" },
                "reason_unobservable_ko": if obs_tier == "partially_observed" {
                    "구독 내 후보 리소스가 식별되었으나 게스트 OS/내부 패키지 패치 여부가 자동 관측 불가해 운영자 확인을 요청합니다."
                } else {
                    "고위험/KEV 취약점이나 자동 스캐너 관측 기록이 없어 최소 확인 인터뷰를 요청합니다."
                },
                "question_ko": format!("{} ({})에 대한 실제 워크로드 영향·패치 또는 완화 조치 적용 여부를 확인해 주세요.", cve_id, if prod.is_empty() { "관련 제품" } else { prod.as_str() }),
                "choices": standard_cve_interview_choices(),
                "cadence_days": 30,
                "execution_authority": false
            })
        } else {
            Value::Null
        };
        if let Some(obj) = item.as_object_mut() {
            let src_feed = effective
                .entry_source_feeds
                .get(&cve_id)
                .map(String::as_str)
                .unwrap_or(if rt_hit { "runtime_code_security" } else { "msrc_csaf_baseline" });
            let is_cisa_kev = effective.entry_cisa_kev.contains(&cve_id);
            let kev_due = effective
                .entry_kev_due_dates
                .get(&cve_id)
                .cloned()
                .map(Value::String)
                .unwrap_or(Value::Null);
            obj.insert("source_feed".to_string(), json!(src_feed));
            obj.insert("cisa_kev".to_string(), json!(is_cisa_kev));
            obj.insert("kev_due_date".to_string(), kev_due);
            obj.insert("observation_evidence".to_string(), obs_ev);
            obj.insert("interview".to_string(), interview.unwrap_or(Value::Null));
            obj.insert("interview_request".to_string(), iv_req);
        }
    }

    let eval_source = if msrc_proj_cnt > 0 {
        "msrc-csaf-shadow-assessment"
    } else if effective.live_meta.synced_at_unix > 0 {
        "repository-catalog+live-feeds"
    } else {
        "repository-catalog"
    };
    let runtime_cves_truncated = runtime_cve_rows.len() > MAX_RUNTIME_CVE_ROWS;
    if runtime_cves_truncated {
        runtime_cve_rows.truncate(MAX_RUNTIME_CVE_ROWS);
    }
    let db_status = if db_available { "measured" } else { "not-measured" };
    let source_label = match (db_available, effective.live_meta.synced_at_unix > 0) {
        (true, true) => "msrc-csaf-catalog+live-feeds+postgres",
        (false, true) => "msrc-csaf-catalog+live-feeds",
        (true, false) => "msrc-csaf-catalog+postgres",
        (false, false) => "msrc-csaf-catalog",
    };

    json!({
        "measurement_status": "measured",
        "db_measurement_status": db_status,
        "runtime_metrics_available": db_available,
        "source": source_label,
        "evaluation_source": eval_source,
        "source_revision": catalog.source_revision,
        "advisories_digest": catalog.advisories_digest,
        "crosswalk_digest": catalog.crosswalk_digest,
        "loaded_at_unix": catalog.loaded_at_unix,
        "live_feed_sync": effective.live_meta,
        "summary": {
            "msrc_total_cves": catalog.cves.len(),
            "baseline_msrc_cves": effective.live_meta.baseline_cve_count,
            "live_msrc_delta_cves": effective.live_meta.msrc_delta_count,
            "live_cisa_kev_cves": effective.live_meta.cisa_kev_count,
            "unified_total_cves": catalog.cves.len() + runtime_cves.len().saturating_sub(msrc_runtime_matched),
            "msrc_total_advisories": catalog.total_advisories,
            "exploited_count": catalog.exploited_count,
            "publicly_disclosed_count": catalog.publicly_disclosed_count,
            "critical_count": catalog.critical_count,
            "high_count": catalog.high_count,
            "medium_count": catalog.medium_count,
            "low_count": catalog.low_count,
            "product_mapping_count": catalog.product_mapping_count,
            "runtime_detected_unique_cves": if db_available { json!(runtime_cves.len()) } else { Value::Null },
            "runtime_msrc_crosswalk_matched": if db_available { json!(msrc_runtime_matched) } else { Value::Null },
            "interview_required_count": cve_interview_required_cnt,
            "auto_observed_count": cve_auto_observed_cnt,
            "not_in_scope_count": cve_not_in_scope_cnt,
            "filtered_total": total_filtered
        },
        "limit": lim,
        "offset": off,
        "cves": combined_items,
        "runtime_cves": runtime_cve_rows,
        "runtime_cves_truncated": runtime_cves_truncated
    })
}
