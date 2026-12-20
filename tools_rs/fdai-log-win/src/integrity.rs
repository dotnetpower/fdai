//! Evidence-integrity accounting: decides whether the supplied logs are trustworthy and complete
//! enough for an absence of findings to mean anything.
//!
//! An analyzer that only counts what it can see reports "clean" for a host whose logs were
//! selectively erased, truncated, corrupted, or never audited. This module records those facts
//! (record-ID continuity, checksum failures, undecodable records, silent windows, missing audit
//! categories) so the verdict can say "insufficient evidence" instead of "no breach".
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::evtx_parser::EvtxIntegrity;
use crate::model::{OnPremEvent, Severity};
use crate::time_util::unix_ms_to_iso_utc;

const MAX_TRACKED_STREAMS: usize = 512;
const MAX_INTERVALS_PER_STREAM: usize = 2_048;
const MAX_HOURS_PER_STREAM: usize = 24 * 400;
const MS_PER_HOUR: i64 = 3_600_000;
/// Minimum active hours before a silent run is meaningful for a stream.
const SILENCE_MIN_ACTIVE_HOURS: usize = 12;
const SILENCE_MIN_RUN_HOURS: i64 = 6;
/// Logon activity required before the absence of process-creation audit events is a blind spot.
const AUDIT_BLIND_SPOT_MIN_LOGONS: u64 = 50;
const INSUFFICIENT_LOSS_RATIO: f64 = 0.25;
const MAX_REPORTED_ISSUES: usize = 200;

/// How far the supplied evidence can support a "nothing found" conclusion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSufficiency {
    /// No structural defect observed; absence of findings is meaningful.
    #[default]
    Sufficient,
    /// Defects observed; absence of findings only holds for the intact portion of the logs.
    Degraded,
    /// Enough evidence is missing or tampered with that absence of findings proves nothing.
    Insufficient,
}

impl EvidenceSufficiency {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sufficient => "sufficient",
            Self::Degraded => "degraded",
            Self::Insufficient => "insufficient",
        }
    }

    #[must_use]
    pub const fn label_ko(self) -> &'static str {
        match self {
            Self::Sufficient => "증거 충분",
            Self::Degraded => "증거 일부 훼손·누락",
            Self::Insufficient => "증거 불충분",
        }
    }

    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Sufficient => "Evidence sufficient",
            Self::Degraded => "Evidence partially damaged or missing",
            Self::Insufficient => "Evidence insufficient",
        }
    }
}

/// One concrete, attributable integrity defect.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntegrityIssue {
    /// `INT-EVTX-FILECRC` | `INT-EVTX-CRC` | `INT-EVTX-STALE` | `INT-EVTX-LOSS` | `INT-EVTX-STRUCT` | `INT-EVTX-NOCRC` | `INT-SEQ-GAP` |
    /// `INT-SILENCE` | `INT-AUDIT-PROC` | `INT-SEQ-RESTART` | `INT-COVERAGE`.
    pub issue_id: String,
    pub severity: Severity,
    pub host: String,
    pub channel: String,
    pub source: String,
    pub count: u64,
    pub first_ts_ms: Option<i64>,
    pub last_ts_ms: Option<i64>,
    pub detail_ko: String,
    pub detail_en: String,
}

/// Aggregate evidence-integrity verdict attached to the analysis report.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EvidenceIntegrityReport {
    pub level: EvidenceSufficiency,
    pub evtx_files_checked: usize,
    pub evtx_files_with_defects: usize,
    pub records_expected: u64,
    pub records_lost: u64,
    pub sequence_gap_records: u64,
    pub issues: Vec<IntegrityIssue>,
    /// Share of the six canonical telemetry layers that were supplied (`0..=100`).
    #[serde(default)]
    pub coverage_pct: u32,
    #[serde(default)]
    pub unobserved_layers_en: Vec<String>,
    #[serde(default)]
    pub unobserved_layers_ko: Vec<String>,
    pub summary_ko: String,
    pub summary_en: String,
}

/// Merged, ordered intervals of observed record IDs with the timestamps at both ends.
#[derive(Clone, Debug, Default)]
struct SequenceTrack {
    /// start id -> (end id, timestamp at start, timestamp at end)
    intervals: BTreeMap<u64, (u64, i64, i64)>,
    overflowed: bool,
    /// Records whose ID lies inside an already-observed interval but whose time does not, which
    /// means the numbering restarted (log cleared, replaced, or two logs merged).
    epoch_conflicts: u64,
}

/// One hole between two observed ID intervals.
struct SequenceGap {
    missing: u64,
    before_ts: i64,
    after_ts: i64,
    /// Time moves backwards across the hole: a numbering restart, not lost records.
    restarted: bool,
}

/// Clock jitter and out-of-order delivery tolerated before time is considered to have regressed.
const EPOCH_TOLERANCE_MS: i64 = 10 * 60 * 1000;

impl SequenceTrack {
    fn insert(&mut self, id: u64, ts: i64) {
        if let Some((&start, &(end, t0, t1))) = self.intervals.range(..=id).next_back() {
            if id <= end {
                if ts > 0
                    && t0 > 0
                    && t1 > 0
                    && (ts < t0.min(t1) - EPOCH_TOLERANCE_MS
                        || ts > t0.max(t1) + EPOCH_TOLERANCE_MS)
                {
                    self.epoch_conflicts = self.epoch_conflicts.saturating_add(1);
                }
                return;
            }
            if id == end.saturating_add(1) {
                self.intervals.insert(start, (id, t0, ts));
                self.merge_with_next(start);
                return;
            }
        }
        if self.intervals.len() >= MAX_INTERVALS_PER_STREAM {
            self.overflowed = true;
            return;
        }
        self.intervals.insert(id, (id, ts, ts));
        self.merge_with_next(id);
    }

    fn merge_with_next(&mut self, start: u64) {
        let Some(&(end, t0, _)) = self.intervals.get(&start) else {
            return;
        };
        let next_start = end.saturating_add(1);
        if let Some((next_end, _, next_t1)) = self.intervals.remove(&next_start) {
            self.intervals.insert(start, (next_end, t0, next_t1));
        }
    }

    /// Every hole between observed ID intervals, with the times on either side.
    fn gaps(&self) -> Vec<SequenceGap> {
        let mut out = Vec::new();
        let mut prev: Option<(u64, i64)> = None;
        for (&start, &(end, t0, t1)) in &self.intervals {
            if let Some((prev_end, prev_t)) = prev {
                let missing = start.saturating_sub(prev_end).saturating_sub(1);
                if missing > 0 {
                    out.push(SequenceGap {
                        missing,
                        before_ts: prev_t,
                        after_ts: t0,
                        restarted: prev_t > 0 && t0 > 0 && t0 < prev_t - EPOCH_TOLERANCE_MS,
                    });
                }
            }
            prev = Some((end, t1));
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
struct HostAuditFlags {
    logon_events: u64,
    process_creation: bool,
    log_cleared: bool,
}

/// Streaming collector fed by the engine for every parsed event and every `.evtx` file.
#[derive(Clone, Debug, Default)]
pub struct EvidenceIntegrityTracker {
    sequences: BTreeMap<(String, String), SequenceTrack>,
    active_hours: BTreeMap<(String, String), BTreeSet<i64>>,
    hosts: BTreeMap<String, HostAuditFlags>,
    files: Vec<(String, EvtxIntegrity)>,
    excluded_host_events: u64,
    excluded_stream_events: u64,
    excluded_hours: u64,
}

impl EvidenceIntegrityTracker {
    pub fn observe_event(&mut self, ev: &OnPremEvent) {
        let host = ev.computer.trim().to_ascii_lowercase();
        if host.is_empty() || host == "-" {
            return;
        }
        let channel = ev.channel.trim().to_ascii_lowercase();
        let is_security = channel == "security";
        if let Some(eid) = ev.event_id {
            if self.hosts.contains_key(&host) || self.hosts.len() < MAX_TRACKED_STREAMS {
                let flags = self.hosts.entry(host.clone()).or_default();
                if is_security && matches!(eid, 4624 | 4625 | 4634 | 4672) {
                    flags.logon_events = flags.logon_events.saturating_add(1);
                }
                let sysmon_process =
                    eid == 1 && ev.provider.to_ascii_lowercase().contains("sysmon");
                if (is_security && eid == 4688) || sysmon_process {
                    flags.process_creation = true;
                }
                if (is_security && eid == 1102) || (channel == "system" && eid == 104) {
                    flags.log_cleared = true;
                }
            } else { self.excluded_host_events = self.excluded_host_events.saturating_add(1); }
        }
        if channel.is_empty() {
            return;
        }
        let key = (host, channel);
        if !self.sequences.contains_key(&key) && self.sequences.len() >= MAX_TRACKED_STREAMS {
            self.excluded_stream_events = self.excluded_stream_events.saturating_add(1);
            return;
        }
        if let Some(rec) = ev.record_id.filter(|r| *r > 0) {
            self.sequences
                .entry(key.clone())
                .or_default()
                .insert(rec, ev.timestamp_ms);
        }
        if ev.timestamp_ms > 0 {
            let hours = self.active_hours.entry(key).or_default();
            if hours.len() < MAX_HOURS_PER_STREAM {
                hours.insert(ev.timestamp_ms.div_euclid(MS_PER_HOUR));
            } else if !hours.contains(&ev.timestamp_ms.div_euclid(MS_PER_HOUR)) {
                self.excluded_hours = self.excluded_hours.saturating_add(1);
            }
        }
    }
}

/// A whole-day silence in one host's logs.
#[derive(Clone, Debug)]
pub struct HostDayGap {
    pub host: String,
    pub missing_days: i64,
    pub from_day: String,
    pub to_day: String,
    /// Another host logged during the silent days, so the log source itself went quiet.
    pub peers_active: bool,
}

fn day_label(day: i64) -> String {
    unix_ms_to_iso_utc(day.saturating_mul(24 * MS_PER_HOUR))
        .chars()
        .take(10)
        .collect()
}

impl EvidenceIntegrityTracker {
    /// True when at least one host reported timestamps, so per-host day coverage is meaningful.
    #[must_use]
    pub fn has_host_days(&self) -> bool {
        !self.active_hours.is_empty()
    }

    /// Whole days with no logs between two active days, reported per host.
    #[must_use]
    pub fn host_day_gaps(&self) -> Vec<HostDayGap> {
        let mut per_host: BTreeMap<&str, BTreeSet<i64>> = BTreeMap::new();
        for ((host, _), hours) in &self.active_hours {
            per_host
                .entry(host.as_str())
                .or_default()
                .extend(hours.iter().map(|h| h.div_euclid(24)));
        }
        let mut out = Vec::new();
        for (host, days) in &per_host {
            let ordered: Vec<i64> = days.iter().copied().collect();
            for pair in ordered.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if b - a < 2 {
                    continue;
                }
                let peers_active = per_host
                    .iter()
                    .any(|(other, d)| other != host && d.range(a + 1..b).next().is_some());
                out.push(HostDayGap {
                    host: (*host).to_string(),
                    missing_days: b - a - 1,
                    from_day: day_label(a),
                    to_day: day_label(b),
                    peers_active,
                });
                if out.len() >= MAX_REPORTED_ISSUES {
                    return out;
                }
            }
        }
        out
    }

    pub fn add_evtx_file(&mut self, path: &str, integrity: EvtxIntegrity) {
        self.files.push((path.to_string(), integrity));
    }

    #[must_use]
    pub fn finalize(&self) -> EvidenceIntegrityReport {
        let mut issues: Vec<IntegrityIssue> = Vec::new();
        let excluded = self.excluded_host_events.saturating_add(self.excluded_stream_events).saturating_add(self.excluded_hours);
        if excluded > 0 {
            issues.push(IntegrityIssue { issue_id: "INT-CAP".into(), severity: Severity::Medium, host: String::new(), channel: String::new(), source: String::new(), count: excluded, first_ts_ms: None, last_ts_ms: None,
                detail_ko: format!("증거 추적 상한으로 호스트 이벤트 {}건, 스트림 이벤트 {}건, 시간 관측 {}건이 제외되었습니다.", self.excluded_host_events, self.excluded_stream_events, self.excluded_hours),
                detail_en: format!("Evidence tracking caps excluded {} host events, {} stream events and {} hour observations; absence is not conclusive.", self.excluded_host_events, self.excluded_stream_events, self.excluded_hours) });
        }
        let mut records_expected = 0u64;
        let mut records_lost = 0u64;
        let mut files_with_defects = 0usize;
        let mut header_crc_absent = 0u64;
        let mut data_crc_absent = 0u64;
        let mut clean_crc_absent = false;

        for (path, f) in &self.files {
            records_expected = records_expected.saturating_add(f.records_expected);
            records_lost = records_lost.saturating_add(f.records_lost());
            header_crc_absent = header_crc_absent.saturating_add(f.header_crc_absent);
            data_crc_absent = data_crc_absent.saturating_add(f.data_crc_absent);
            clean_crc_absent |= !f.file_dirty && f.header_crc_absent.saturating_add(f.data_crc_absent) > 0;
            if f.has_hard_defect() {
                files_with_defects += 1;
            }
            push_file_issues(&mut issues, path, f);
        }
        if header_crc_absent.saturating_add(data_crc_absent) > 0 {
            issues.push(IntegrityIssue {
                issue_id: String::from("INT-EVTX-NOCRC"),
                severity: if clean_crc_absent { Severity::Medium } else { Severity::Low },
                host: String::new(),
                channel: String::new(),
                source: String::new(),
                count: header_crc_absent.saturating_add(data_crc_absent),
                first_ts_ms: None,
                last_ts_ms: None,
                detail_ko: format!(
                    "체크섬이 기록되지 않은 EVTX 청크가 있어({}개 헤더, {}개 데이터) 변조 여부를 검증할 수 없습니다. 활성 로그가 아닌 파일의 누락은 증거 신뢰도를 낮춥니다.",
                    header_crc_absent, data_crc_absent
                ),
                detail_en: format!(
                    "Some EVTX chunks carry no checksum ({header_crc_absent} header, {data_crc_absent} data); tampering cannot be verified for them. Missing checksums in non-dirty files degrade evidence."
                ),
            });
        }

        let mut sequence_gap_records = 0u64;
        let mut escalated_gap = false;
        for ((host, channel), track) in &self.sequences {
            let cleared = self.hosts.get(host).is_some_and(|h| h.log_cleared);
            let mut restarts = track.epoch_conflicts;
            let mut restart_span: (Option<i64>, Option<i64>) = (None, None);
            for gap in track.gaps() {
                if gap.restarted {
                    restarts = restarts.saturating_add(1);
                    restart_span = (
                        (gap.before_ts > 0).then_some(gap.before_ts),
                        (gap.after_ts > 0).then_some(gap.after_ts),
                    );
                    continue;
                }
                let (missing, before, after) = (gap.missing, gap.before_ts, gap.after_ts);
                sequence_gap_records = sequence_gap_records.saturating_add(missing);
                let severity = if cleared {
                    Severity::High
                } else {
                    Severity::Medium
                };
                escalated_gap |= cleared;
                issues.push(IntegrityIssue {
                    issue_id: String::from("INT-SEQ-GAP"),
                    severity,
                    host: host.clone(),
                    channel: channel.clone(),
                    source: String::new(),
                    count: missing,
                    first_ts_ms: (before > 0).then_some(before),
                    last_ts_ms: (after > 0).then_some(after),
                    detail_ko: format!(
                        "`{host}`의 `{channel}` 로그에서 EventRecordID가 {missing}건 연속 누락되었습니다({} ~ {}). 선택적 삭제, 로그 순환 시 일부 아카이브 미제출, 또는 로그 삭제 후 번호 재시작일 수 있습니다.",
                        fmt_ts(before),
                        fmt_ts(after)
                    ),
                    detail_en: format!(
                        "`{host}` `{channel}` is missing {missing} consecutive EventRecordID value(s) ({} to {}). Causes include selective deletion, a rotated archive that was not supplied, or numbering restarting after a log clear.",
                        fmt_ts(before),
                        fmt_ts(after)
                    ),
                });
            }
            if restarts > 0 {
                // A restart that follows a recorded clear is expected; one without it means the
                // log was replaced or emptied without leaving the audit event behind.
                let severity = if cleared {
                    Severity::Low
                } else {
                    Severity::Medium
                };
                issues.push(IntegrityIssue {
                    issue_id: String::from("INT-SEQ-RESTART"),
                    severity,
                    host: host.clone(),
                    channel: channel.clone(),
                    source: String::new(),
                    count: restarts,
                    first_ts_ms: restart_span.0,
                    last_ts_ms: restart_span.1,
                    detail_ko: format!(
                        "`{host}`의 `{channel}` 로그에서 EventRecordID 번호가 {restarts}회 되돌아갔습니다. 삭제 이벤트가 있으면 정상적인 삭제 후 재시작이고, 없으면 로그 파일이 교체되거나 흔적 없이 비워졌을 수 있습니다."
                    ),
                    detail_en: format!(
                        "`{host}` `{channel}` EventRecordID numbering restarted {restarts} time(s). With a recorded clear this is the expected restart; without one the log file may have been replaced or emptied silently."
                    ),
                });
            }
            if track.overflowed {
                issues.push(IntegrityIssue {
                    issue_id: String::from("INT-SEQ-GAP"),
                    severity: Severity::Low,
                    host: host.clone(),
                    channel: channel.clone(),
                    source: String::new(),
                    count: 0,
                    first_ts_ms: None,
                    last_ts_ms: None,
                    detail_ko: format!("`{host}`의 `{channel}` 기록 번호가 과도하게 분산되어 연속성 검사가 일부만 수행되었습니다."),
                    detail_en: format!("`{host}` `{channel}` record numbering is too fragmented; continuity checking was only partial."),
                });
            }
        }

        self.push_silence_issues(&mut issues);
        self.push_audit_blind_spots(&mut issues);

        issues.sort_by(|a, b| {
            b.severity
                .cmp(&a.severity)
                .then_with(|| a.issue_id.cmp(&b.issue_id))
                .then_with(|| a.host.cmp(&b.host))
                .then_with(|| a.channel.cmp(&b.channel))
        });
        if issues.len() > MAX_REPORTED_ISSUES {
            let omitted = issues.len() - MAX_REPORTED_ISSUES;
            issues.truncate(MAX_REPORTED_ISSUES - 1);
            issues.push(IntegrityIssue { issue_id: "INT-REPORT-CAP".into(), severity: Severity::Medium, host: String::new(), channel: String::new(), source: String::new(), count: omitted as u64 + 1, first_ts_ms: None, last_ts_ms: None,
                detail_ko: format!("보고 상한으로 증거 이슈 {omitted}건이 상세 목록에서 제외되었습니다."), detail_en: format!("The integrity report cap omitted {omitted} further evidence issues.") });
        }

        let denominator = records_expected.max(1) as f64;
        let loss_ratio = records_lost as f64 / denominator;
        let level =
            if (records_expected >= 20 && loss_ratio >= INSUFFICIENT_LOSS_RATIO) || escalated_gap {
                EvidenceSufficiency::Insufficient
            } else if issues.iter().any(|i| i.severity >= Severity::Medium) {
                EvidenceSufficiency::Degraded
            } else {
                EvidenceSufficiency::Sufficient
            };

        let (summary_ko, summary_en) =
            summarize(level, &issues, records_lost, sequence_gap_records);
        EvidenceIntegrityReport {
            level,
            evtx_files_checked: self.files.len(),
            evtx_files_with_defects: files_with_defects,
            records_expected,
            records_lost,
            sequence_gap_records,
            issues,
            coverage_pct: 100,
            unobserved_layers_en: Vec::new(),
            unobserved_layers_ko: Vec::new(),
            summary_ko,
            summary_en,
        }
    }

    fn push_silence_issues(&self, issues: &mut Vec<IntegrityIssue>) {
        let mut peer_hours: BTreeMap<&str, BTreeMap<i64, usize>> = BTreeMap::new();
        for ((_, channel), hours) in &self.active_hours {
            let per_hour = peer_hours.entry(channel.as_str()).or_default();
            for h in hours {
                *per_hour.entry(*h).or_insert(0) += 1;
            }
        }
        for ((host, channel), hours) in &self.active_hours {
            if hours.len() < SILENCE_MIN_ACTIVE_HOURS {
                continue;
            }
            let Some(peers) = peer_hours.get(channel.as_str()) else {
                continue;
            };
            let mut prev: Option<i64> = None;
            for &h in hours {
                if let Some(p) = prev {
                    let run = h - p - 1;
                    if run >= SILENCE_MIN_RUN_HOURS {
                        let peer_active = ((p + 1)..h)
                            .filter(|x| peers.get(x).is_some_and(|n| *n >= 2))
                            .count() as i64;
                        // Only suspicious when other hosts kept logging through the silent window.
                        if peer_active * 2 >= run {
                            issues.push(IntegrityIssue {
                                issue_id: String::from("INT-SILENCE"),
                                severity: Severity::Medium,
                                host: host.clone(),
                                channel: channel.clone(),
                                source: String::new(),
                                count: run as u64,
                                first_ts_ms: Some((p + 1) * MS_PER_HOUR),
                                last_ts_ms: Some(h * MS_PER_HOUR),
                                detail_ko: format!(
                                    "`{host}`의 `{channel}` 로그가 {run}시간 동안 비어 있으나 같은 시간대에 다른 호스트는 기록을 남겼습니다({} ~ {}). 에이전트 중단, 로그 삭제, 수집 누락을 확인하세요.",
                                    fmt_ts((p + 1) * MS_PER_HOUR),
                                    fmt_ts(h * MS_PER_HOUR)
                                ),
                                detail_en: format!(
                                    "`{host}` `{channel}` is silent for {run} hour(s) while other hosts kept logging ({} to {}). Check for a stopped agent, deleted records, or missing collection.",
                                    fmt_ts((p + 1) * MS_PER_HOUR),
                                    fmt_ts(h * MS_PER_HOUR)
                                ),
                            });
                        }
                    }
                }
                prev = Some(h);
            }
        }
    }

    fn push_audit_blind_spots(&self, issues: &mut Vec<IntegrityIssue>) {
        for (host, flags) in &self.hosts {
            if flags.logon_events > 0 && !flags.process_creation {
                issues.push(IntegrityIssue {
                    issue_id: String::from("INT-AUDIT-PROC"),
                    severity: if flags.logon_events >= AUDIT_BLIND_SPOT_MIN_LOGONS { Severity::Medium } else { Severity::Low },
                    host: host.clone(),
                    channel: String::from("security"),
                    source: String::new(),
                    count: flags.logon_events,
                    first_ts_ms: None,
                    last_ts_ms: None,
                    detail_ko: format!(
                        "`{host}`에서 로그온 이벤트는 {}건 관측되지만 프로세스 생성(4688/Sysmon 1) 기록이 없습니다. 명령줄 기반 탐지(자격 증명 덤프, 원격 실행, 랜섬웨어 준비 행위)가 동작할 수 없는 사각지대입니다.",
                        flags.logon_events
                    ),
                    detail_en: format!(
                        "`{host}` produced {} logon events but no process-creation records (4688/Sysmon 1). Command-line based detections (credential dumping, remote execution, ransomware staging) cannot fire there.",
                        flags.logon_events
                    ),
                });
            }
        }
    }
}

fn push_file_issues(issues: &mut Vec<IntegrityIssue>, path: &str, f: &EvtxIntegrity) {
    let base =
        |issue_id: &str, severity: Severity, count: u64, ko: String, en: String| IntegrityIssue {
            issue_id: issue_id.to_string(),
            severity,
            host: String::new(),
            channel: String::new(),
            source: path.to_string(),
            count,
            first_ts_ms: None,
            last_ts_ms: None,
            detail_ko: ko,
            detail_en: en,
        };
    if f.file_header_crc_failure || f.file_header_crc_absent {
        let (severity, ko, en) = if f.file_header_crc_failure {
            (Severity::High,
             format!("`{path}`의 EVTX 파일 헤더 체크섬이 일치하지 않습니다. 청크 수와 파일 헤더를 신뢰할 수 없습니다."),
             format!("The EVTX file-header checksum in `{path}` does not match. The declared chunk count and header cannot be trusted."))
        } else if f.file_dirty {
            (Severity::Low,
             format!("`{path}`의 활성 EVTX 파일 헤더 체크섬이 없습니다. 파일 헤더를 검증할 수 없습니다."),
             format!("The dirty EVTX file `{path}` has no file-header checksum; its header cannot be verified."))
        } else {
            (Severity::Medium,
             format!("`{path}`의 EVTX 파일 헤더 체크섬이 없습니다. 청크 수와 파일 헤더를 검증할 수 없습니다."),
             format!("The EVTX file `{path}` has no file-header checksum; its declared chunk count and header cannot be verified."))
        };
        issues.push(base("INT-EVTX-FILECRC", severity, 1, ko, en));
    }
    if f.crc_stale_in_dirty_file > 0 {
        issues.push(base(
            "INT-EVTX-STALE",
            Severity::Medium,
            f.crc_stale_in_dirty_file,
            format!("`{path}`의 활성 플래그가 설정된 EVTX 청크 {}개가 체크섬과 일치하지 않습니다. 활성 기록 지연일 수도 있지만 변조 여부를 검증할 수 없습니다.", f.crc_stale_in_dirty_file),
            format!("{} dirty-flagged EVTX chunk(s) in `{path}` fail their stored checksums. Active-write lag is possible, but tampering cannot be ruled out.", f.crc_stale_in_dirty_file),
        ));
    }
    let crc_bad = f.header_crc_failures.saturating_add(f.data_crc_failures);
    if crc_bad > 0 {
        issues.push(base(
            "INT-EVTX-CRC",
            Severity::High,
            crc_bad,
            format!("`{path}`의 EVTX 청크 {crc_bad}개가 저장된 체크섬과 일치하지 않습니다. 파일 손상 또는 사후 변조일 수 있으며 해당 청크의 이벤트는 신뢰할 수 없습니다."),
            format!("{crc_bad} EVTX chunk(s) in `{path}` fail their stored checksum; the file is corrupted or was altered after writing, and events from those chunks are untrustworthy."),
        ));
    }
    let lost = f.records_lost();
    if lost > 0 {
        let ratio = lost as f64 / f.records_expected.max(lost) as f64;
        let severity = if ratio >= 0.05 {
            Severity::High
        } else {
            Severity::Medium
        };
        issues.push(base(
            "INT-EVTX-LOSS",
            severity,
            lost,
            format!("`{path}`에서 청크 헤더상 존재해야 할 레코드 {lost}건을 복구하지 못했습니다(프레임 소실 {}건, 디코딩 실패 {}건).", f.records_unframed(), f.records_undecoded),
            format!("{lost} record(s) that chunk headers say exist could not be recovered from `{path}` ({} unframed, {} undecodable).", f.records_unframed(), f.records_undecoded),
        ));
    }
    let structural = f.unparsable_chunks.saturating_add(f.truncated_chunks);
    let missing_chunks = f.declared_chunks.saturating_sub(f.chunks_total);
    if structural.saturating_add(missing_chunks) > 0 {
        issues.push(base(
            "INT-EVTX-STRUCT",
            Severity::Medium,
            structural.saturating_add(missing_chunks),
            format!("`{path}`의 구조 결함: 해석 불가 청크 {}개, 잘린 청크 {}개, 헤더에 선언되었으나 없는 청크 {}개.", f.unparsable_chunks, f.truncated_chunks, missing_chunks),
            format!("Structural defects in `{path}`: {} unparsable chunk(s), {} truncated chunk(s), {} declared-but-absent chunk(s).", f.unparsable_chunks, f.truncated_chunks, missing_chunks),
        ));
    }
}

/// Telemetry coverage below this percentage makes an absence of findings unreliable.
const COVERAGE_DEGRADED_BELOW_PCT: u32 = 50;

impl EvidenceIntegrityReport {
    pub(crate) fn apply_input_gaps(&mut self, mut gaps: Vec<IntegrityIssue>) {
        if gaps.is_empty() {
            return;
        }
        gaps.append(&mut self.issues);
        if gaps.len() > MAX_REPORTED_ISSUES {
            let omitted = gaps.len() - (MAX_REPORTED_ISSUES - 1);
            gaps.truncate(MAX_REPORTED_ISSUES - 1);
            gaps.push(IntegrityIssue {
                issue_id: "INT-REPORT-CAP".into(),
                severity: Severity::High,
                host: String::new(),
                channel: String::new(),
                source: String::new(),
                count: omitted as u64,
                first_ts_ms: None,
                last_ts_ms: None,
                detail_ko: "입력 증거 결손의 상세 보고 한도를 초과했습니다.".into(),
                detail_en: "Additional input gaps exceeded the detail reporting limit.".into(),
            });
        }
        self.issues = gaps;
        self.level = EvidenceSufficiency::Insufficient;
        (self.summary_ko, self.summary_en) = summarize(
            self.level, &self.issues, self.records_lost, self.sequence_gap_records,
        );
    }

    /// Fold telemetry-layer coverage into the verdict: evidence that is structurally intact but
    /// covers only a few layers cannot support a "nothing found" conclusion for the rest.
    pub fn apply_coverage(&mut self, coverage_pct: u32, unobserved: &[(String, String)]) {
        self.coverage_pct = coverage_pct;
        self.unobserved_layers_en = unobserved.iter().map(|(en, _)| en.clone()).collect();
        self.unobserved_layers_ko = unobserved.iter().map(|(_, ko)| ko.clone()).collect();
        if unobserved.is_empty() {
            return;
        }
        let thin = coverage_pct < COVERAGE_DEGRADED_BELOW_PCT;
        let list_en = self.unobserved_layers_en.join(", ");
        let list_ko = self.unobserved_layers_ko.join(", ");
        self.issues.push(IntegrityIssue {
            issue_id: String::from("INT-COVERAGE"),
            severity: if thin { Severity::Medium } else { Severity::Low },
            host: String::new(),
            channel: String::new(),
            source: String::new(),
            count: unobserved.len() as u64,
            first_ts_ms: None,
            last_ts_ms: None,
            detail_ko: format!(
                "텔레메트리 6개 계층 중 {coverage_pct}%만 제출되었습니다. 미제출 계층: {list_ko}. 해당 계층의 침해 여부는 이 분석으로 판단할 수 없습니다."
            ),
            detail_en: format!(
                "Only {coverage_pct}% of the six telemetry layers were supplied. Not supplied: {list_en}. Compromise of those layers cannot be judged from this analysis."
            ),
        });
        if thin && self.level == EvidenceSufficiency::Sufficient {
            self.level = EvidenceSufficiency::Degraded;
            self.summary_ko = format!(
                "{}: 제출된 로그가 일부 계층에만 한정됩니다(커버리지 {coverage_pct}%). 탐지 결과가 없어도 미제출 계층({list_ko})은 확인되지 않았습니다.",
                self.level.label_ko()
            );
            self.summary_en = format!(
                "{}: the supplied logs cover only part of the environment ({coverage_pct}% coverage). An absence of findings says nothing about the layers not supplied ({list_en}).",
                self.level.label_en()
            );
        }
    }
}

fn summarize(
    level: EvidenceSufficiency,
    issues: &[IntegrityIssue],
    records_lost: u64,
    gap_records: u64,
) -> (String, String) {
    let n = issues
        .iter()
        .filter(|i| i.severity >= Severity::Medium)
        .count();
    match level {
        EvidenceSufficiency::Sufficient => (
            String::from("로그 구조 무결성 검사에서 결함이 발견되지 않았습니다."),
            String::from("No structural integrity defect was found in the supplied logs."),
        ),
        _ => (
            format!(
                "{}: 중요 결함 {n}건(복구 불가 레코드 {records_lost}건, 연속성 누락 {gap_records}건). 탐지 결과가 없더라도 침해가 없다는 뜻이 아닙니다.",
                level.label_ko()
            ),
            format!(
                "{}: {n} significant defect(s) ({records_lost} unrecoverable record(s), {gap_records} record(s) missing from the sequence). An absence of findings does not mean no breach.",
                level.label_en()
            ),
        ),
    }
}

fn fmt_ts(ts_ms: i64) -> String {
    if ts_ms > 0 {
        unix_ms_to_iso_utc(ts_ms)
    } else {
        String::from("unknown")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(host: &str, channel: &str, rec: u64, ts: i64, eid: u32) -> OnPremEvent {
        OnPremEvent {
            computer: host.to_string(),
            channel: channel.to_string(),
            record_id: Some(rec),
            timestamp_ms: ts,
            event_id: Some(eid),
            ..OnPremEvent::default()
        }
    }

    #[test]
    fn low_activity_process_audit_gap_is_visible_but_not_hard_failure() {
        let mut t = EvidenceIntegrityTracker::default();
        t.observe_event(&ev("HOST1", "Security", 1, 1_700_000_000_000, 4624));
        let report = t.finalize();
        assert!(report.issues.iter().any(|i| i.issue_id == "INT-AUDIT-PROC" && i.severity == Severity::Low));
        assert_eq!(report.level, EvidenceSufficiency::Sufficient);
    }

    #[test]
    fn integrity_caps_are_explicit_not_silent() {
        let mut t = EvidenceIntegrityTracker::default();
        assert_eq!(t.finalize().level, EvidenceSufficiency::Sufficient);
        for n in 0..=MAX_TRACKED_STREAMS {
            t.observe_event(&ev(&format!("HOST{n}"), "Security", 1, 1_700_000_000_000, 4624));
        }
        let report = t.finalize();
        assert_eq!(report.level, EvidenceSufficiency::Degraded);
        assert!(report.issues.iter().any(|i| i.issue_id == "INT-CAP" && i.count == 2));
        for n in 0..=MAX_REPORTED_ISSUES {
            t.add_evtx_file(&format!("file{n}"), EvtxIntegrity { file_header_crc_failure: true, ..EvtxIntegrity::default() });
        }
        let report = t.finalize();
        assert_eq!(report.issues.len(), MAX_REPORTED_ISSUES);
        assert!(report.issues.iter().any(|i| i.issue_id == "INT-REPORT-CAP"));
    }

    #[test]
    fn numbering_restart_is_reported_as_restart_not_lost_records() {
        let mut t = EvidenceIntegrityTracker::default();
        let base = 1_700_000_000_000i64;
        for i in 5_000..5_020u64 {
            t.observe_event(&ev("SRV1", "Security", i, base + i as i64, 4624));
        }
        // Same host numbering restarts at 1 a day later with no clear event recorded.
        for i in 1..=20u64 {
            t.observe_event(&ev(
                "SRV1",
                "Security",
                i,
                base + 86_400_000 + i as i64,
                4624,
            ));
        }
        let r = t.finalize();
        assert_eq!(r.sequence_gap_records, 0);
        assert!(r
            .issues
            .iter()
            .any(|i| i.issue_id == "INT-SEQ-RESTART" && i.severity == Severity::Medium));
        assert_eq!(r.level, EvidenceSufficiency::Degraded);
    }

    #[test]
    fn restart_that_overwrites_existing_ids_is_detected_by_time_conflict() {
        let mut t = EvidenceIntegrityTracker::default();
        let base = 1_700_000_000_000i64;
        for i in 1..=50u64 {
            t.observe_event(&ev("SRV1", "Security", i, base + i as i64 * 1_000, 4624));
        }
        for i in 1..=10u64 {
            t.observe_event(&ev(
                "SRV1",
                "Security",
                i,
                base + 7 * 86_400_000 + i as i64,
                4624,
            ));
        }
        let r = t.finalize();
        assert!(r.issues.iter().any(|i| i.issue_id == "INT-SEQ-RESTART"));
    }

    #[test]
    fn thin_telemetry_coverage_degrades_otherwise_sufficient_evidence() {
        let mut r = EvidenceIntegrityTracker::default().finalize();
        assert_eq!(r.level, EvidenceSufficiency::Sufficient);
        r.apply_coverage(
            33,
            &[(
                String::from("Active Directory / DC"),
                String::from("Active Directory · 도메인 컨트롤러"),
            )],
        );
        assert_eq!(r.level, EvidenceSufficiency::Degraded);
        assert!(r
            .issues
            .iter()
            .any(|i| i.issue_id == "INT-COVERAGE" && i.severity == Severity::Medium));
        let mut full = EvidenceIntegrityTracker::default().finalize();
        full.apply_coverage(100, &[]);
        assert_eq!(full.level, EvidenceSufficiency::Sufficient);
    }

    #[test]
    fn host_day_gap_is_reported_per_host_and_marks_peer_activity() {
        let mut t = EvidenceIntegrityTracker::default();
        let day = 86_400_000i64;
        let base = 1_700_000_000_000i64 / day * day;
        // SRV1 logs on days 0 and 4; SRV2 keeps logging every day.
        for d in [0i64, 4] {
            t.observe_event(&ev(
                "SRV1",
                "Security",
                d as u64 + 1,
                base + d * day + 1_000,
                4624,
            ));
        }
        for d in 0..=4i64 {
            t.observe_event(&ev(
                "SRV2",
                "Security",
                d as u64 + 1,
                base + d * day + 1_000,
                4624,
            ));
        }
        let gaps = t.host_day_gaps();
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].host, "srv1");
        assert_eq!(gaps[0].missing_days, 3);
        assert!(gaps[0].peers_active);
    }

    #[test]
    fn consecutive_days_produce_no_day_gap() {
        let mut t = EvidenceIntegrityTracker::default();
        let day = 86_400_000i64;
        let base = 1_700_000_000_000i64 / day * day;
        for d in 0..3i64 {
            t.observe_event(&ev(
                "SRV1",
                "Security",
                d as u64 + 1,
                base + d * day + 1_000,
                4624,
            ));
        }
        assert!(t.host_day_gaps().is_empty());
        assert!(t.has_host_days());
    }

    #[test]
    fn contiguous_sequence_is_sufficient() {
        let mut t = EvidenceIntegrityTracker::default();
        for i in 1..=100u64 {
            t.observe_event(&ev(
                "SRV1",
                "Application",
                i,
                1_700_000_000_000 + i as i64,
                1000,
            ));
        }
        let r = t.finalize();
        assert_eq!(r.level, EvidenceSufficiency::Sufficient);
        assert_eq!(r.sequence_gap_records, 0);
    }

    #[test]
    fn out_of_order_and_merged_files_do_not_create_false_gaps() {
        let mut t = EvidenceIntegrityTracker::default();
        for i in (1..=10u64).chain(21..=30).chain(11..=20) {
            t.observe_event(&ev(
                "SRV1",
                "Security",
                i,
                1_700_000_000_000 + i as i64,
                4624,
            ));
        }
        assert_eq!(t.finalize().sequence_gap_records, 0);
    }

    #[test]
    fn missing_record_ids_are_reported_and_degrade_evidence() {
        let mut t = EvidenceIntegrityTracker::default();
        for i in (1..=10u64).chain(16..=20) {
            t.observe_event(&ev(
                "SRV1",
                "Security",
                i,
                1_700_000_000_000 + i as i64,
                4624,
            ));
        }
        let r = t.finalize();
        assert_eq!(r.sequence_gap_records, 5);
        assert_eq!(r.level, EvidenceSufficiency::Degraded);
    }

    #[test]
    fn gap_plus_log_clear_is_insufficient() {
        let mut t = EvidenceIntegrityTracker::default();
        for i in (1..=10u64).chain(16..=20) {
            t.observe_event(&ev(
                "SRV1",
                "Security",
                i,
                1_700_000_000_000 + i as i64,
                4624,
            ));
        }
        t.observe_event(&ev("SRV1", "Security", 21, 1_700_000_000_100, 1102));
        assert_eq!(t.finalize().level, EvidenceSufficiency::Insufficient);
    }

    #[test]
    fn checksum_failure_and_heavy_record_loss_is_insufficient() {
        let mut t = EvidenceIntegrityTracker::default();
        t.add_evtx_file(
            "Security.evtx",
            EvtxIntegrity {
                chunks_total: 4,
                header_crc_failures: 1,
                records_expected: 100,
                records_framed: 60,
                ..EvtxIntegrity::default()
            },
        );
        let r = t.finalize();
        assert_eq!(r.level, EvidenceSufficiency::Insufficient);
        assert_eq!(r.evtx_files_with_defects, 1);
        assert!(r.issues.iter().any(|i| i.issue_id == "INT-EVTX-CRC"));
        assert!(r.issues.iter().any(|i| i.issue_id == "INT-EVTX-LOSS"));
    }

    #[test]
    fn dirty_file_checksum_staleness_degrades_evidence() {
        let mut t = EvidenceIntegrityTracker::default();
        t.add_evtx_file(
            "live.evtx",
            EvtxIntegrity {
                chunks_total: 2,
                crc_stale_in_dirty_file: 2,
                file_dirty: true,
                records_expected: 10,
                records_framed: 10,
                ..EvtxIntegrity::default()
            },
        );
        let report = t.finalize();
        assert_eq!(report.level, EvidenceSufficiency::Degraded);
        assert_eq!(report.evtx_files_with_defects, 1);
        assert!(report.issues.iter().any(|i| i.issue_id == "INT-EVTX-STALE"));
    }

    #[test]
    fn missing_chunk_checksums_degrade_only_non_dirty_files() {
        let mut t = EvidenceIntegrityTracker::default();
        t.add_evtx_file("live.evtx", EvtxIntegrity {
            chunks_total: 1, header_crc_absent: 1, data_crc_absent: 1, file_dirty: true,
            ..EvtxIntegrity::default()
        });
        assert_eq!(t.finalize().level, EvidenceSufficiency::Sufficient);
        t.add_evtx_file("offline.evtx", EvtxIntegrity {
            chunks_total: 1, header_crc_absent: 1, data_crc_absent: 1,
            ..EvtxIntegrity::default()
        });
        let report = t.finalize();
        assert_eq!(report.level, EvidenceSufficiency::Degraded);
        assert_eq!(report.evtx_files_with_defects, 1);
        assert!(report.issues.iter().any(|i| i.issue_id == "INT-EVTX-NOCRC" && i.severity == Severity::Medium));
    }

    #[test]
    fn host_silent_while_peers_log_is_flagged_but_collective_silence_is_not() {
        let mut t = EvidenceIntegrityTracker::default();
        let h = MS_PER_HOUR;
        for hour in 0..40i64 {
            for host in ["a", "b", "c"] {
                if host == "a" && (10..30).contains(&hour) {
                    continue;
                }
                t.observe_event(&ev(
                    host,
                    "Security",
                    hour as u64 * 10 + 1,
                    1_700_000_000_000 + hour * h,
                    4624,
                ));
            }
        }
        let r = t.finalize();
        assert!(r
            .issues
            .iter()
            .any(|i| i.issue_id == "INT-SILENCE" && i.host == "a"));
        assert!(!r
            .issues
            .iter()
            .any(|i| i.issue_id == "INT-SILENCE" && i.host == "b"));
    }

    #[test]
    fn busy_host_without_process_creation_audit_is_a_blind_spot() {
        let mut t = EvidenceIntegrityTracker::default();
        for i in 1..=60u64 {
            t.observe_event(&ev(
                "SRV1",
                "Security",
                i,
                1_700_000_000_000 + i as i64,
                4624,
            ));
        }
        assert!(t
            .finalize()
            .issues
            .iter()
            .any(|i| i.issue_id == "INT-AUDIT-PROC"));
        t.observe_event(&ev("SRV1", "Security", 61, 1_700_000_000_100, 4688));
        assert!(!t
            .finalize()
            .issues
            .iter()
            .any(|i| i.issue_id == "INT-AUDIT-PROC"));
    }
}
