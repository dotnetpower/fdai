// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an answer misses because the identity of the Console has no read permission in Entra ID. These are no
//! roles of a subscription: an administrator of Entra gives them with a command, so the card shows that command.

use serde_json::{json, Value};

use super::planned_evidence::PlannedEvidence;
use super::AppState;
use crate::repos::chat::LookupResult;

/// How the records write a name that the directory did not tell.
const UNREADABLE: [&str; 3] = ["name not readable", "whose name could not be read", "a person whose name FDAI does not store"];
const SIGN_IN_LOG: &str = "AuditLog.Read.All";

fn lacks_a_name(results: &[LookupResult]) -> bool {
    results.iter().flat_map(|r| &r.lines).any(|line| UNREADABLE.iter().any(|words| line.contains(words)))
}

/// A question about who signed in, and not about the sign-in page of an application.
fn is_about_sign_ins(question: &str) -> bool {
    let text = question.to_lowercase();
    ["로그인 기록", "로그인 이력", "로그인 로그", "로그인 실패", "로그인한 사", "sign-in log", "signin log", "sign-ins", "failed sign-in"].iter().any(|words| text.contains(words))
        || ["entra", "엔트라"].iter().any(|name| text.contains(name)) && ["로그인", "sign-in", "signin", "감사", "audit"].iter().any(|word| text.contains(word))
}

fn need(id: &str, permissions: &[&str]) -> Value {
    let is_log = permissions.contains(&SIGN_IN_LOG);
    let effect = match (is_log, permissions.len()) {
        (true, 1) => ("Entra 로그인 기록과 감사 기록을 읽습니다", "Reads the sign-ins and the audit log of Entra"),
        (true, _) => ("Entra 로그인 기록을 읽고 계정 ID를 이름으로 보여 줍니다", "Reads the sign-ins of Entra and shows names instead of account IDs"),
        _ => ("계정 ID를 사람, 그룹, 앱 이름으로 보여 줍니다", "Shows the names of people, groups and apps instead of their IDs"),
    };
    json!({
        "key": null, "entra": true, "role": permissions.join(", "), "scope": "",
        "place": { "ko": "Entra ID (읽기만)", "en": "Entra ID (read only)" }, "effect": { "ko": effect.0, "en": effect.1 },
        "account": { "ko": "콘솔이 쓰는 관리 ID", "en": "The managed identity of the Console" },
        "is_person": false, "lendable": false, "settling": false,
        "command": crate::domains::settings::graph_grant_command(id, permissions)
    })
}

/// Adds the permission to the card under the answer, when the answer shows that it is missing.
pub(super) async fn add(state: &AppState, question: &str, planned: &mut PlannedEvidence, refused: &[&'static str], english: bool) {
    let mut permissions = if lacks_a_name(&planned.results) { refused.to_vec() } else { Vec::new() };
    if is_about_sign_ins(question) {
        let log = crate::repos::operations::entra_log_monitor::load_latest_entra_snapshot_value(&state.db, "24h").await;
        if log["source_surfaces"]["entra_graph_signins"]["status"] == "permission_denied" {
            permissions.push(SIGN_IN_LOG);
        }
    }
    if permissions.is_empty() {
        return;
    }
    // On the computer of a person their own sign-in asks, and that gets no such permission.
    let Some(id) = crate::directory_search::own_identity(state.trust_easy_auth).await else { return };
    let need = need(&id, &permissions);
    planned.gaps.push(format!(
        "FDAI lacks the read permission {} in Entra ID ({}). A card under the answer holds the command for an administrator, so say in one line what was not read and do not explain how to give it",
        permissions.join(", "), need["effect"][if english { "en" } else { "ko" }].as_str().unwrap_or_default()
    ));
    planned.access.missing.push(need);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_answer_with_an_unreadable_name_asks_for_the_directory() {
        let with = |line: &str| [LookupResult { lines: vec![line.into()], ..LookupResult::default() }];
        assert!(lacks_a_name(&with("- name not readable (User) [principal ID p]: Owner")));
        assert!(!lacks_a_name(&with("- ann (User) [principal ID p]: Owner")));
    }

    #[test]
    fn a_question_about_an_application_is_not_about_the_sign_ins() {
        for question in ["어제 로그인 실패가 많은 계정은?", "Entra 감사 로그에서 바뀐 것", "Show failed sign-ins of today"] {
            assert!(is_about_sign_ins(question), "{question}");
        }
        for question in ["콘솔 로그인 화면이 안 열려", "VM에 로그인하는 방법", "감사 로그 보여줘"] {
            assert!(!is_about_sign_ins(question), "{question}");
        }
    }

    #[test]
    fn one_command_gives_every_missing_permission_to_this_identity_only() {
        let id = "00000000-0000-0000-0000-000000000001";
        let need = need(id, &["User.ReadBasic.All", SIGN_IN_LOG]);
        let command = need["command"].as_str().unwrap_or_default();
        assert!(command.contains(&format!("IDENTITY_ID=\"{id}\"")), "{command}");
        assert!(command.contains("for PERMISSION in User.ReadBasic.All AuditLog.Read.All; do") && !command.contains('<'), "{command}");
        assert_eq!(need["lendable"], false);
    }
}
