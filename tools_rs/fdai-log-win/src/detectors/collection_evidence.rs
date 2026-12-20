use std::io::Read;
use std::path::Path;

use serde::Deserialize;

use crate::integrity::IntegrityIssue;
use crate::model::Severity;

const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize)]
struct Manifest {
    host: String,
    results: Vec<CollectionResult>,
}

#[derive(Deserialize)]
struct CollectionResult {
    target: String,
    status: CollectionStatus,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum CollectionStatus {
    Ok,
    Failed,
}

fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let mut bytes = Vec::new();
    crate::reader::open_forensic_readonly(path)?
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("unable to read collection manifest: {e}"))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(String::from("collection manifest exceeds the size limit"));
    }
    // Windows PowerShell 5 writes a UTF-8 BOM for Out-File -Encoding utf8.
    let payload = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let manifest: Manifest =
        serde_json::from_slice(payload).map_err(|e| format!("invalid collection manifest: {e}"))?;
    if manifest.host.trim().is_empty()
        || manifest.results.is_empty()
        || manifest.results.iter().any(|r| r.target.trim().is_empty())
    {
        return Err(String::from(
            "collection manifest is missing a host or collection results",
        ));
    }
    Ok(manifest)
}

/// Returns true for collector metadata rather than a stream of security events.
pub(super) fn consume_sidecar(path: &Path, issues: &mut Vec<IntegrityIssue>) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    match name.to_ascii_lowercase().as_str() {
        "collection-manifest.json" => match read_manifest(path) {
            Ok(manifest) => {
                for result in manifest.results {
                    if matches!(result.status, CollectionStatus::Failed) {
                        let mut issue = gap(
                            "INT-COLLECTION",
                            1,
                            "The collector reported a requested source as unavailable.",
                            "수집기가 요청한 출처에서 로그를 수집하지 못했습니다.",
                        );
                        issue.host = manifest.host.chars().take(255).collect();
                        issue.channel = result.target.chars().take(255).collect();
                        issues.push(issue);
                    }
                }
            }
            Err(detail) => issues.push(gap(
                "INT-COLLECTION",
                1,
                &detail,
                "수집 매니페스트를 검증하지 못했습니다.",
            )),
        },
        "collection-failures.txt" => issues.push(gap(
            "INT-COLLECTION",
            1,
            "A collection failure log was supplied. Review it before judging the scope.",
            "수집 실패 로그가 포함되었습니다. 조사 범위를 판단하기 전에 실패 내역을 확인하세요.",
        )),
        "audit-policy.txt" | "sha256_manifest.txt" => {}
        _ => return false,
    }
    true
}

pub(super) fn gap(id: &str, count: u64, en: &str, ko: &str) -> IntegrityIssue {
    IntegrityIssue {
        issue_id: id.into(),
        severity: Severity::High,
        host: String::new(),
        channel: String::new(),
        source: String::new(),
        count,
        first_ts_ms: None,
        last_ts_ms: None,
        detail_ko: ko.into(),
        detail_en: en.into(),
    }
}
