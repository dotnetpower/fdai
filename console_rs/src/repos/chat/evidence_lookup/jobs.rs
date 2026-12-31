// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The regular jobs of FDAI: how often each one runs, when it ran last and what it found.

use super::*;

/// The jobs as the screen of regular jobs calls them.
const NAMES: [(&str, &str, &str); 20] = [
    ("inventory", "Azure 리소스 목록 갱신", "Update the Azure resource list"),
    ("activity-log", "Azure 활동 로그 수집", "Collect the Azure activity log"),
    ("metrics", "지표 수집", "Collect metrics"),
    ("logs", "로그 수집", "Collect logs"),
    ("rules", "운영 규칙 점검", "Check the operating rules"),
    ("resource-health", "리소스 상태 확인", "Check the resource health"),
    ("service-health", "Azure 장애 공지 확인", "Check the Azure service notices"),
    ("network-config", "네트워크 설정 확인", "Check the network settings"),
    ("guest-logs", "VM 내부 로그 확인", "Check the logs inside VMs"),
    ("recovery", "백업 상태 확인", "Check the backups"),
    ("cost", "비용 수집", "Collect the costs"),
    ("ai-agents", "AI 에이전트 찾기", "Look for AI agents"),
    ("pg-direct-access", "데이터베이스 직접 접속 감시", "Watch direct database access"),
    ("defender-cves", "Defender 취약점 목록 읽기", "Read the Defender vulnerabilities"),
    ("package-vulnerabilities", "패키지와 이미지 취약점 목록 갱신", "Update the package and image vulnerability list"),
    ("threat-feeds", "위협 정보 읽기", "Read the threat feeds"),
    ("entra-logs", "로그인 기록 분석", "Analyse the sign-ins"),
    ("recovery-points", "복구 지점 시각 확인", "Read the restore point times"),
    ("readiness", "FDAI 연결 점검", "Check the FDAI connections"),
    ("catalog", "규칙 목록 불러오기", "Load the rules"),
];

/// The numbers of a result that say something to a person.
const NUMBERS: [(&str, &str); 14] = [
    ("observed_resources_count", "resources checked"),
    ("event_count", "new activities"),
    ("targets_probed", "targets asked"),
    ("targets_succeeded", "targets answered"),
    ("row_count", "log lines"),
    ("error_count", "errors"),
    ("resources_scanned", "resources checked"),
    ("open_findings", "open findings"),
    ("items_observed", "records read"),
    ("signins", "sign-ins"),
    ("signals", "signals to check"),
    ("exploited_cves", "vulnerabilities used in attacks"),
    ("rules_count", "rules"),
    ("count", "vulnerabilities"),
];

fn epoch(at: &str) -> i64 {
    crate::repos::operations::parse_utc_iso_epoch_secs(at).unwrap_or(0)
}

/// The state in words, by the rules of the screen. A job is late after five missed runs, but never
/// before 15 minutes. A state that is not known is never called done.
fn state_of(job: &Value, now: i64) -> String {
    let status = job["status"].as_str().unwrap_or("").to_ascii_lowercase();
    let not_ready = job["decision"].as_str().is_some_and(|d| d != "ready");
    let not_measured = job["measurement_state"].as_str().is_some_and(|m| m != "measured");
    match status.as_str() {
        "error" | "failed" | "failure" | "unavailable" => return String::from("FAILED"),
        _ if not_ready => return String::from("FAILED"),
        "degraded" | "partial" | "warning" => return String::from("only partly done"),
        _ if not_measured => return String::from("only partly done"),
        "disabled" | "not_configured" | "not-configured" | "off" => return String::from("switched off"),
        "" if ["defender-cves", "entra-logs", "recovery-points", "readiness"].iter().any(|id| job["id"] == *id) => {}
        "healthy" | "ok" | "ready" | "measured" | "complete" | "completed" | "succeeded" | "synced" => {}
        _ => return String::from("its state is not recorded"),
    }
    let interval = job["interval_seconds"].as_i64().unwrap_or(0);
    let last = epoch(job["last_run"].as_str().unwrap_or(""));
    if interval > 0 && last > 0 && now - last > (interval * 5).max(900) {
        String::from("LATE, it should have run again")
    } else {
        String::from("done")
    }
}

fn every(seconds: i64) -> String {
    match seconds {
        0 => String::from("runs when the server starts"),
        s if s < 3600 => format!("every {} min", s / 60),
        s => format!("every {} h", s / 3600),
    }
}

fn job_line(job: &Value, now: i64) -> String {
    let id = job["id"].as_str().unwrap_or("");
    let (ko, en) = NAMES.iter().find(|(known, _, _)| *known == id).map_or((id, id), |(_, ko, en)| (*ko, *en));
    let numbers: Vec<String> = NUMBERS.iter().filter_map(|(key, words)| job[*key].as_i64().map(|n| format!("{n} {words}"))).collect();
    format!(
        "- {ko} ({en}) | {} | last run {} | {}{}",
        every(job["interval_seconds"].as_i64().unwrap_or(0)),
        format_iso_utc_to_kst(job["last_run"].as_str().unwrap_or("")),
        state_of(job, now),
        if numbers.is_empty() { String::new() } else { format!(" | {}", numbers.join(", ")) }
    )
}

/// When the vulnerability list was received. This is not the time at which somebody looked at it.
fn list_line(run: &Value) -> String {
    let count = run["merged_total_cves"].as_i64().unwrap_or(0);
    let at = format_iso_utc_to_kst(run["completed_at"].as_str().unwrap_or(""));
    let how = if run["trigger"] == "manual_api" { "a person asked for it" } else { "by itself at the server start" };
    match run["status"].as_str().unwrap_or("") {
        "synced" => format!("{at} | received, {count} vulnerabilities | {how}"),
        "partial" => format!("{at} | only partly received, {count} vulnerabilities | {how}"),
        _ => format!("{at} | FAILED, the earlier list stays in use | {how}"),
    }
}

/// The download of the vulnerability list has a record of its own and is a regular job like the others.
fn with_list(jobs: usize, failed: usize, lists: &[Value]) -> (usize, usize) {
    lists.first().map_or((jobs, failed), |run| {
        (jobs + 1, failed + usize::from(!matches!(run["status"].as_str(), Some("synced" | "partial"))))
    })
}

pub(super) async fn jobs(db: &DbHandle, lookup: &EvidenceLookup) -> LookupResult {
    let mut result = LookupResult::new(lookup, "regular jobs of FDAI");
    let read = crate::repos::operations::fetch_scheduler_runs(db).await;
    let Some(all) = read["regular_jobs"].as_array() else {
        return result.failed();
    };
    let now = epoch(&crate::domains::chat::now_utc_iso());
    let late = all.iter().filter(|j| state_of(j, now).starts_with("LATE")).count();
    let bad = all.iter().filter(|j| state_of(j, now).starts_with("FAILED")).count();
    let lists = read["cve_sync_runs"].as_array().map_or(&[][..], Vec::as_slice);
    let (count, bad) = with_list(all.len(), bad, lists);
    result.total = i64::try_from(count).ok();
    result.listed = count;
    result.lines.push(format!("{count} regular jobs have a result: {bad} failed and {late} are late. Times are the last runs, in Korean time."));
    result.totals.push((format!("실패 {bad}개, 늦어진 작업 {late}개"), format!("{bad} failed, {late} late")));
    for job in all {
        result.lines.push(job_line(job, now));
        let at = job["last_run"].as_str().unwrap_or("");
        if at > result.observed_at.as_str() {
            result.observed_at = at.to_string();
        }
    }
    if lists.is_empty() {
        result.lines.push(String::from("취약점(CVE) 목록 동기화 (Synchronise the vulnerability list): no run is recorded, so it is not known when the list was received."));
    } else {
        result.lines.push(String::from("취약점(CVE) 목록 동기화 (Synchronise the vulnerability list), the newest first. The first one that was received is when the list was last received:"));
        result.lines.extend(lists.iter().take(3).map(|run| format!("  - {}", list_line(run))));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_says_its_name_how_often_it_runs_and_whether_it_is_late() {
        let job = json!({"id": "resource-health", "status": "healthy", "interval_seconds": 300, "last_run": "2026-12-31T10:00:00Z", "items_observed": 57});
        let at = epoch("2026-12-31T10:00:00Z");
        let line = job_line(&job, at + 600);
        assert!(line.starts_with("- 리소스 상태 확인 (Check the resource health) | every 5 min | last run "), "{line}");
        assert!(line.contains("19:00") && line.ends_with("| done | 57 records read"), "{line}");
        assert!(state_of(&job, at + 1501).starts_with("LATE"));
        // One slow run of a job that runs each minute is no stop.
        let minute = json!({"status": "healthy", "interval_seconds": 60, "last_run": "2026-12-31T10:00:00Z"});
        assert_eq!(state_of(&minute, at + 899), "done");
    }

    #[test]
    fn the_vulnerability_list_counts_as_one_job() {
        assert_eq!(with_list(18, 0, &[]), (18, 0));
        assert_eq!(with_list(18, 1, &[json!({"status": "synced"}), json!({"status": "failed"})]), (19, 1));
        assert_eq!(with_list(18, 0, &[json!({"status": "failed"})]), (19, 1));
    }

    #[test]
    fn a_state_that_is_not_good_is_never_called_done() {
        for (job, said) in [
            (json!({"status": "unavailable"}), "FAILED"),
            (json!({"id": "readiness", "decision": "blocked"}), "FAILED"),
            (json!({"id": "entra-logs", "measurement_state": "partial"}), "only partly done"),
            (json!({"status": "disabled"}), "switched off"),
            (json!({"id": "metrics"}), "its state is not recorded"),
            (json!({"id": "readiness", "decision": "ready"}), "done"),
        ] {
            assert_eq!(state_of(&job, 0), said, "{job}");
        }
    }

    #[test]
    fn the_chat_and_the_screen_call_a_job_the_same() {
        let screen = include_str!("../../../../templates/operations/scripts/22-task-screens.js");
        for (id, ko, en) in NAMES {
            assert!(screen.contains(&format!("[[\"{ko}\", \"{en}\"]")), "{id}");
        }
    }

    #[test]
    fn a_failed_download_does_not_read_as_a_new_list() {
        let run = |status: &str| list_line(&json!({"status": status, "completed_at": "2026-12-31T09:42:41Z", "merged_total_cves": 14442, "trigger": "startup_auto"}));
        assert!(run("synced").contains("18:42") && run("synced").contains("received, 14442"), "{}", run("synced"));
        assert!(run("failed").contains("FAILED") && !run("failed").contains("14442"));
    }
}
