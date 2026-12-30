// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Where the records of Entra ID sign-ins and directory changes come from, and what stays unseen.
//!
//! Log Analytics is read first, Microsoft Graph (beta) where a kind of record is not exported there,
//! and Graph v1.0 last. v1.0 has only sign-ins that a person did, without the protocol and without
//! whether MFA was required. A gap is reported; it never looks like "nothing happened".
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::readiness::{s, PolicyReadinessAdvisory, ReadinessAdvisorySeverity};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityRecordKind {
    /// Sign-ins that a person did.
    Interactive,
    /// Sign-ins that an app did for a person, for example with a stored password or a token.
    Automatic,
    ServicePrincipal,
    ManagedIdentity,
    DirectoryChange,
    /// Risks that Identity Protection found (Entra ID P2).
    RiskEvent,
}

impl IdentityRecordKind {
    pub const ALL: [Self; 6] = [
        Self::Interactive,
        Self::Automatic,
        Self::ServicePrincipal,
        Self::ManagedIdentity,
        Self::DirectoryChange,
        Self::RiskEvent,
    ];

    /// Log Analytics table of this kind.
    #[must_use]
    pub const fn table(self) -> &'static str {
        match self {
            Self::Interactive => "SigninLogs",
            Self::Automatic => "AADNonInteractiveUserSignInLogs",
            Self::ServicePrincipal => "AADServicePrincipalSignInLogs",
            Self::ManagedIdentity => "AADManagedIdentitySignInLogs",
            Self::DirectoryChange => "AuditLogs",
            Self::RiskEvent => "AADUserRiskEvents",
        }
    }

    const fn controls(self) -> &'static [&'static str] {
        match self {
            Self::Interactive => &["fdai.mon.ex-01", "fdai.mon.ex-02"],
            Self::Automatic | Self::RiskEvent => &["fdai.mon.ex-01"],
            Self::ServicePrincipal | Self::ManagedIdentity => &["fdai.mon.ex-08"],
            Self::DirectoryChange => &[
                "fdai.mon.ex-02", "fdai.mon.ex-07", "fdai.mon.ex-13", "fdai.mon.ex-14", "fdai.mon.ex-15",
            ],
        }
    }

    const fn name(self) -> (&'static str, &'static str) {
        match self {
            Self::Interactive => ("sign-ins of people", "사용자가 직접 한 로그인"),
            Self::Automatic => ("sign-ins that apps do for people", "앱이 사용자 대신 한 로그인"),
            Self::ServicePrincipal => ("sign-ins of service principals", "서비스 주체 로그인"),
            Self::ManagedIdentity => ("sign-ins of managed identities", "관리 ID 로그인"),
            Self::DirectoryChange => ("Entra ID changes", "Entra ID 변경 기록"),
            Self::RiskEvent => ("Identity Protection risks", "Identity Protection 위험 기록"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityRecordSource {
    LogAnalytics,
    GraphBeta,
    GraphV1,
    #[default]
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdentityKindStatus {
    pub source: IdentityRecordSource,
    /// Why Microsoft Graph did not answer, as a short code.
    pub error: Option<String>,
}

/// Source of every kind in the latest cycle. Empty until the first cycle ran.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IdentitySourceStatus {
    pub kinds: BTreeMap<IdentityRecordKind, IdentityKindStatus>,
}

impl IdentitySourceStatus {
    pub fn set(&mut self, kind: IdentityRecordKind, source: IdentityRecordSource, error: Option<String>) {
        self.kinds.insert(kind, IdentityKindStatus { source, error });
    }

    #[must_use]
    pub fn source_of(&self, kind: IdentityRecordKind) -> IdentityRecordSource {
        self.kinds.get(&kind).map(|k| k.source).unwrap_or_default()
    }

    #[must_use]
    pub fn from_graph(&self, kind: IdentityRecordKind) -> bool {
        matches!(self.source_of(kind), IdentityRecordSource::GraphBeta | IdentityRecordSource::GraphV1)
    }

    /// An empty `table` loses nothing, because its records are read from Microsoft Graph.
    #[must_use]
    pub fn replaces_table(&self, table: &str) -> bool {
        IdentityRecordKind::ALL
            .into_iter()
            .any(|k| k.table().eq_ignore_ascii_case(table.trim()) && self.from_graph(k))
    }
}

fn controls_of(kinds: &[IdentityRecordKind]) -> Vec<String> {
    let set: BTreeSet<&str> = kinds.iter().flat_map(|k| k.controls().iter().copied()).collect();
    set.into_iter().map(String::from).collect()
}

fn why(error: Option<&str>) -> (String, String) {
    match error {
        Some(e) if e.contains("403") || e.contains("401") => (
            String::from("Microsoft Graph refused the request, so the permission or an Entra ID P1 license is missing."),
            String::from("Microsoft Graph가 조회를 거부했습니다. 권한이나 Entra ID P1 라이선스가 없는 상태입니다."),
        ),
        Some(e) if e.contains("disabled") => (
            String::from("Reading from Microsoft Graph is turned off."),
            String::from("Microsoft Graph 조회가 꺼져 있습니다."),
        ),
        Some(_) => (
            String::from("Microsoft Graph did not answer."),
            String::from("Microsoft Graph가 응답하지 않았습니다."),
        ),
        None => (String::new(), String::new()),
    }
}

/// What the current sources leave unseen, and that Microsoft Graph stands in for Log Analytics.
pub(super) fn identity_source_advisories(status: &IdentitySourceStatus) -> Vec<PolicyReadinessAdvisory> {
    use IdentityRecordKind as Kind;
    let mut out = Vec::new();
    if status.kinds.is_empty() {
        return out;
    }
    // Identity Protection needs its own license; the P2 prerequisite tells about it.
    let unread: Vec<Kind> = Kind::ALL
        .into_iter()
        .filter(|k| *k != Kind::RiskEvent && status.source_of(*k) == IdentityRecordSource::None)
        .collect();
    let list = |kinds: &[Kind], korean: bool| {
        let names: Vec<&str> = kinds.iter().map(|k| if korean { k.name().1 } else { k.name().0 }).collect();
        names.join(", ")
    };
    let advisory = |code: &str, severity, controls: Vec<String>, summary: (String, String), fix: (&str, &str)| {
        PolicyReadinessAdvisory {
            code: s(code),
            severity,
            category: s("telemetry_source"),
            policy_key: s("identity_sources"),
            auto_detectable: true,
            affected_controls: controls,
            summary_en: summary.0,
            summary_ko: summary.1,
            remediation_en: s(fix.0),
            remediation_ko: s(fix.1),
        }
    };
    if !unread.is_empty() {
        let error = unread.iter().find_map(|k| status.kinds.get(k).and_then(|x| x.error.as_deref()));
        let (en, ko) = why(error);
        out.push(advisory(
            "identity_records_not_readable",
            ReadinessAdvisorySeverity::Warning,
            controls_of(&unread),
            (
                format!("These records cannot be seen: {}. {en}", list(&unread, false)).trim_end().to_string(),
                format!("다음 기록을 볼 수 없습니다: {}. {ko}", list(&unread, true)).trim_end().to_string(),
            ),
            (
                "Send the Entra ID logs to Log Analytics, or give the FDAI identity AuditLog.Read.All on Microsoft Graph (needs Entra ID P1).",
                "Entra ID 로그를 Log Analytics로 보내거나, FDAI의 ID에 Microsoft Graph AuditLog.Read.All 권한을 주세요(Entra ID P1 필요).",
            ),
        ));
    }
    if status.source_of(Kind::Interactive) == IdentityRecordSource::GraphV1 {
        out.push(advisory(
            "identity_records_without_protocol",
            ReadinessAdvisorySeverity::Warning,
            controls_of(&[Kind::Interactive]),
            (
                s("Only Microsoft Graph v1.0 answered. Password spraying is found, but sign-ins that send the password directly (ROPC) and sign-ins without MFA cannot be told apart."),
                s("Microsoft Graph v1.0만 응답했습니다. 비밀번호 대입 공격은 찾지만, 비밀번호를 직접 보내는 로그인(ROPC)과 MFA 없는 로그인은 구분하지 못합니다."),
            ),
            (
                "Send the Entra ID sign-in logs to Log Analytics. Then nothing depends on Microsoft Graph.",
                "Entra ID 로그인 로그를 Log Analytics로 보내세요. 그러면 Microsoft Graph에 의존하지 않습니다.",
            ),
        ));
    }
    let direct: Vec<Kind> = Kind::ALL.into_iter().filter(|k| status.from_graph(*k)).collect();
    if out.is_empty() && !direct.is_empty() {
        out.push(advisory(
            "identity_records_from_graph",
            ReadinessAdvisorySeverity::Info,
            controls_of(&direct),
            (
                format!("Read directly from Microsoft Graph, because Log Analytics does not have them: {}.", list(&direct, false)),
                format!("Log Analytics에 없어 Microsoft Graph에서 직접 읽습니다: {}.", list(&direct, true)),
            ),
            (
                "No action needed. Send the Entra ID logs to Log Analytics if you want a longer history.",
                "별도 조치가 필요하지 않습니다. 기록을 더 오래 보관하려면 Entra ID 로그를 Log Analytics로 보내세요.",
            ),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use IdentityRecordKind as Kind;
    use IdentityRecordSource as Source;

    fn status(interactive: Source, others: Source) -> IdentitySourceStatus {
        let mut st = IdentitySourceStatus::default();
        for kind in Kind::ALL {
            let source = if kind == Kind::Interactive { interactive } else { others };
            st.set(kind, source, (source == Source::None).then(|| s("graph_http_403")));
        }
        st
    }

    fn codes(st: &IdentitySourceStatus) -> Vec<String> {
        identity_source_advisories(st).into_iter().map(|a| a.code).collect()
    }

    #[test]
    fn a_gap_is_named_and_a_full_picture_is_not() {
        assert!(codes(&IdentitySourceStatus::default()).is_empty(), "nothing is known before the first cycle");
        assert!(codes(&status(Source::LogAnalytics, Source::LogAnalytics)).is_empty());
        assert_eq!(codes(&status(Source::GraphBeta, Source::GraphBeta)), ["identity_records_from_graph"]);
        let limited = status(Source::GraphV1, Source::None);
        assert_eq!(codes(&limited), ["identity_records_not_readable", "identity_records_without_protocol"]);
        let gap = &identity_source_advisories(&limited)[0];
        assert!(gap.summary_ko.contains("서비스 주체 로그인") && gap.summary_ko.contains("P1"), "{}", gap.summary_ko);
        assert!(!gap.summary_ko.contains("사용자가 직접 한 로그인"));
        assert!(gap.affected_controls.contains(&s("fdai.mon.ex-13")));
    }

    #[test]
    fn only_a_table_read_elsewhere_may_be_empty() {
        let mut st = status(Source::GraphBeta, Source::None);
        assert!(st.replaces_table("signinlogs") && !st.replaces_table("AuditLogs"));
        st.set(Kind::Interactive, Source::LogAnalytics, None);
        assert!(!st.replaces_table("SigninLogs"));
        let text = serde_json::to_string(&st).expect("json");
        assert_eq!(serde_json::from_str::<IdentitySourceStatus>(&text).expect("status"), st);
    }
}
