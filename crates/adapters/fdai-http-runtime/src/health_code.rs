// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The short status code of an installation, for example `H1-0.7.5-2-N21.D13-7K`.
//!
//! It is made to be read out on the phone or typed: format, version, overall state, one group for
//! each problem and two check characters. A group is the letter of an area, `1` for attention or `2`
//! for a problem, and a number for the cause. It never holds a name, an address or an identifier.
//! A cause keeps its meaning for ever: add new ones, and never give an old one another meaning.

use std::fmt::Write as _;

pub const FORMAT: &str = "H1";
/// More problems than this are only counted, so that the code stays short.
const MAX_FINDINGS: usize = 6;
/// Without characters that look alike or sound alike.
const CHECK_ALPHABET: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
const CHECK_RANGE: u32 = 31 * 31;

/// Letter, name in Korean and in English.
pub const AREAS: &[(char, &str, &str)] = &[
    ('S', "서비스", "Services"),
    ('D', "데이터베이스", "Database"),
    ('B', "백업과 복원", "Backup and restore"),
    ('C', "Azure 수집", "Azure collection"),
    ('J', "정기 작업", "Regular jobs"),
    ('P', "필요 권한", "Permissions"),
    ('M', "필수 관제 자료", "Mandatory monitoring data"),
    ('A', "AI 모델", "AI model"),
    ('N', "알림 전송", "Alert delivery"),
    ('X', "외부 연결", "Outside connections"),
    ('V', "버전과 데이터베이스 변경", "Version and database changes"),
    ('E', "에이전트 작업 줄", "Agent work queue"),
    ('R', "서비스 오류", "Service errors"),
];

/// Every cause with its meaning in Korean and in English.
pub const CAUSES: &[(&str, &str, &str)] = &[
    ("S11", "서비스가 자주 다시 시작함", "a service restarts often"),
    ("S12", "서비스 응답이 느림", "a service answers slowly"),
    ("S21", "핵심 제어 서비스가 응답하지 않음", "the core control service does not answer"),
    ("S22", "다른 서비스가 응답하지 않음", "another service does not answer"),
    ("D11", "응답이 느림", "slow answers"),
    ("D12", "연결이 많이 쓰임", "many connections in use"),
    ("D13", "빠르게 커짐", "growing fast"),
    ("D14", "오래 도는 조회나 잠금이 있음", "long queries or locks"),
    ("D21", "연결되지 않음", "cannot be reached"),
    ("D22", "연결이 거의 다 찼음", "almost no connection left"),
    ("D23", "읽기 전용이 됨", "became read-only"),
    ("B11", "새 백업이 만들어지지 않음", "no new backup is made"),
    ("B12", "마지막 복원 훈련이 실패함", "the last restore drill failed"),
    ("B13", "자동 백업이 없고 보관한 백업도 오래됨", "no automatic backup and no recent stored one"),
    ("C11", "일부 구독이 늦음", "some subscriptions are late"),
    ("C12", "아직 읽지 않은 구독이 있음", "some subscriptions were not read yet"),
    ("C21", "모든 구독의 수집이 멈춤", "collection stopped for every subscription"),
    ("J11", "일부 작업이 늦거나 실패함", "some jobs are late or failed"),
    ("J21", "대부분의 작업이 멈춤", "most jobs stopped"),
    ("P11", "일부 권한이 없음", "some permissions are missing"),
    ("P21", "자원을 읽을 권한이 없음", "no permission to read resources"),
    ("M11", "일부 항목의 자료가 없음", "some items have no data"),
    ("M12", "대부분의 항목에 자료가 없음", "most items have no data"),
    ("A11", "최근 호출이 실패함", "recent calls failed"),
    ("N11", "일부 알림을 보내지 못함", "some alerts were not sent"),
    ("N21", "알림 채널이 멈춤", "an alert channel stopped"),
    ("X11", "연결이 막힌 주소가 있음", "some addresses are blocked"),
    ("V11", "적용되지 않은 데이터베이스 변경이 있음", "some database changes are not applied"),
    ("E11", "일이 밀려 있음", "work is waiting"),
    ("E12", "처리하지 못하고 제외한 일이 있음", "some work was set aside"),
    ("R11", "계속 나는 오류가 있음", "errors still come"),
    ("R12", "비정상 종료가 있음", "a crash happened"),
];

#[must_use]
pub fn area_of(cause: &str) -> Option<&'static (char, &'static str, &'static str)> {
    AREAS.iter().find(|area| cause.starts_with(area.0))
}

#[must_use]
pub fn meaning_of(cause: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    CAUSES.iter().find(|known| known.0 == cause)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HealthCode {
    /// `0.7.5`, or empty when the service does not know its version.
    pub version: String,
    /// 0 healthy, 1 attention, 2 problem.
    pub level: u8,
    pub findings: Vec<String>,
    /// Findings that did not fit.
    pub more: usize,
    /// Checks without a result. A code with some of them never says that everything is healthy.
    pub unchecked: usize,
}

impl HealthCode {
    /// `findings` in the order of their importance.
    #[must_use]
    pub fn new(version: &str, findings: &[&str], unchecked: usize) -> Self {
        let level = findings.iter().map(|f| if f.as_bytes().get(1) == Some(&b'2') { 2 } else { 1 }).max().unwrap_or(0);
        Self {
            version: plain_version(version),
            level,
            findings: findings.iter().take(MAX_FINDINGS).map(|f| (*f).to_string()).collect(),
            more: findings.len().saturating_sub(MAX_FINDINGS),
            unchecked,
        }
    }

    #[must_use]
    pub fn text(&self) -> String {
        let version = if self.version.is_empty() { "0" } else { &self.version };
        let mut groups = self.findings.clone();
        if self.more > 0 {
            groups.push(format!("+{}", self.more));
        }
        if self.unchecked > 0 {
            groups.push(format!("U{}", self.unchecked));
        }
        let groups = if groups.is_empty() { String::from("OK") } else { groups.join(".") };
        let mut out = format!("{FORMAT}-{version}-{}-{groups}", self.level);
        let check = check_of(&out);
        let _ = write!(out, "-{check}");
        out
    }

    /// Reads a code as a person typed it. `None` for a wrong check or another format.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let text: String = raw.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_uppercase();
        if text.len() > 120 {
            return None;
        }
        let (body, check) = text.rsplit_once('-')?;
        if check_of(body) != check {
            return None;
        }
        let [format, version, level, groups] = body.split('-').collect::<Vec<_>>().try_into().ok()?;
        if format != FORMAT || plain_version(version) != version && version != "0" {
            return None;
        }
        let mut code = Self {
            version: if version == "0" { String::new() } else { version.to_string() },
            level: level.parse().ok().filter(|level| *level <= 2)?,
            findings: Vec::new(),
            more: 0,
            unchecked: 0,
        };
        for group in groups.split('.').filter(|group| *group != "OK") {
            if let Some(count) = group.strip_prefix('+') {
                code.more = count.parse().ok()?;
            } else if let Some(count) = group.strip_prefix('U') {
                code.unchecked = count.parse().ok()?;
            } else if is_cause(group) && code.findings.len() < MAX_FINDINGS {
                code.findings.push(group.to_string());
            } else {
                return None;
            }
        }
        Some(code)
    }
}

/// A cause of a later version is accepted too; only its meaning is unknown here.
fn is_cause(group: &str) -> bool {
    matches!(group.as_bytes(), [b'A'..=b'Z', b'1' | b'2', b'0'..=b'9'])
}

/// `v0.7.5-dev+abc` becomes `0.7.5`. Anything else becomes empty.
fn plain_version(raw: &str) -> String {
    let core = raw.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next().unwrap_or_default();
    let numbers: Vec<&str> = core.split('.').collect();
    let valid = numbers.len() == 3 && numbers.iter().all(|n| (1..=5).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()));
    if valid { core.to_string() } else { String::new() }
}

/// Finds every single wrong character and every swap of two neighbours. It is no protection against
/// a made-up code.
fn check_of(body: &str) -> String {
    let sum = body.bytes().fold(7_u32, |sum, byte| (sum * 37 + u32::from(byte)) % CHECK_RANGE);
    [sum / 31, sum % 31]
        .iter()
        .filter_map(|index| CHECK_ALPHABET.get(usize::try_from(*index).ok()?).map(|byte| char::from(*byte)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_says_the_state_and_is_read_back() {
        let code = HealthCode::new("v0.7.5-dev", &["N21", "D13"], 1);
        let text = code.text();
        assert!(text.starts_with("H1-0.7.5-2-N21.D13.U1-"), "{text}");
        assert_eq!(HealthCode::parse(&text), Some(code));
        assert_eq!(HealthCode::parse(&format!(" {} ", text.to_lowercase())).map(|c| c.level), Some(2));
        let healthy = HealthCode::new("", &[], 0).text();
        assert!(healthy.starts_with("H1-0-0-OK-"), "{healthy}");
        assert!(HealthCode::parse(&healthy).is_some());
    }

    #[test]
    fn many_findings_are_counted() {
        let all: Vec<&str> = CAUSES.iter().map(|c| c.0).collect();
        let code = HealthCode::new("0.7.5", &all, 0);
        assert_eq!(code.more, all.len() - MAX_FINDINGS);
        assert!(code.text().len() < 60);
        assert_eq!(HealthCode::parse(&code.text()), Some(code));
    }

    #[test]
    fn a_wrong_or_swapped_character_is_noticed() {
        let text = HealthCode::new("0.7.5", &["N21", "D13", "C11"], 0).text();
        let bytes = text.as_bytes();
        for at in 0..bytes.len() {
            for other in b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ" {
                if bytes[at] != *other {
                    let mut wrong = bytes.to_vec();
                    wrong[at] = *other;
                    assert_eq!(HealthCode::parse(&String::from_utf8_lossy(&wrong)), None, "{at}");
                }
            }
            if at + 1 < bytes.len() && bytes[at] != bytes[at + 1] {
                let mut wrong = bytes.to_vec();
                wrong.swap(at, at + 1);
                assert_eq!(HealthCode::parse(&String::from_utf8_lossy(&wrong)), None, "{at}");
            }
        }
    }

    #[test]
    fn every_cause_has_one_meaning_in_a_known_area() {
        for (index, cause) in CAUSES.iter().enumerate() {
            assert!(is_cause(cause.0) && area_of(cause.0).is_some(), "{}", cause.0);
            assert!(CAUSES.iter().skip(index + 1).all(|other| other.0 != cause.0), "{}", cause.0);
        }
        assert!(AREAS.iter().all(|a| a.0 != 'U'), "U counts the checks without a result");
    }

    #[test]
    fn the_manual_explains_every_cause() {
        let docs = [
            include_str!("../../../../docs/user-guide/lite-console/settings-ko.md"),
            include_str!("../../../../docs/user-guide/lite-console/settings.md"),
        ];
        for (cause, ko, en) in CAUSES {
            assert!(docs[0].contains(&format!("`{cause}` {ko}")) && docs[1].contains(&format!("`{cause}` {en}")), "{cause}");
        }
        assert!(HealthCode::parse("H1-0.7.5-2-N21.D13-VC").is_some(), "{}", HealthCode::new("0.7.5", &["N21", "D13"], 0).text());
    }
}
