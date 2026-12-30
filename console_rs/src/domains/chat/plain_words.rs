// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The words that an answer uses instead of hard ones, from the same list that checks the screens.
//!
//! People still ask with the old names, so the old and the new name of what they asked about go along
//! with the records: the model then finds the records and answers with the name that the screen shows.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const LIST: &str = include_str!("../../../../config/plain-terms.json");
/// More pairs than one question needs would only take room from the records.
const MAX_PAIRS: usize = 6;

/// Old words with the new ones, the longest first.
fn pairs() -> &'static [(String, String)] {
    static PAIRS: OnceLock<Vec<(String, String)>> = OnceLock::new();
    PAIRS.get_or_init(|| {
        let list: serde_json::Value = serde_json::from_str(LIST).unwrap_or_default();
        let mut pairs = BTreeMap::new();
        for concept in list["concepts"].as_array().into_iter().flatten() {
            for former in concept["former"].as_array().into_iter().flatten().filter_map(|f| f.as_str()) {
                if let Some(ko) = concept["ko"].as_str() {
                    pairs.insert(former.to_string(), ko.to_string());
                }
            }
        }
        for word in list["asked_with"].as_object().into_iter().flatten() {
            if let Some(ko) = word.1.as_str() {
                pairs.insert(word.0.clone(), ko.to_string());
            }
        }
        let mut pairs: Vec<_> = pairs.into_iter().collect();
        pairs.sort_by_key(|(from, _)| std::cmp::Reverse(from.len()));
        pairs
    })
}

/// What the answer is told about its words. The question itself stays as it was asked.
pub(super) fn plain_word_rules(question: &str, english: bool) -> String {
    if english {
        return String::from("- Do not write \"drift\" or \"drifted\". Say \"changed from the baseline\" or what is different.\n");
    }
    let mut rules = String::from(
        "- \"드리프트\", \"판테온\", \"보안 주체\", \"영향 반경\", \"원인 가설\", \"구성 기준선\", \"결정론적\"이라고 쓰지 마세요. 대신 \"기준과 달라진 설정\", \"FDAI 에이전트\", \"사용자와 앱 계정\", \"영향 범위\", \"추정 원인\", \"기준 설정\", \"규칙 기반\"이라고 쓰세요.\n",
    );
    let mut rest = question.to_lowercase();
    let mut asked = Vec::new();
    for (from, to) in pairs() {
        if asked.len() < MAX_PAIRS && rest.contains(&from.to_lowercase()) {
            rest = rest.replace(&from.to_lowercase(), " ");
            asked.push(format!("\"{from}\" = \"{to}\""));
        }
    }
    if !asked.is_empty() {
        rules.push_str(&format!("- 질문에 나온 옛 이름과 지금 이름은 뜻이 같습니다. 답변에는 지금 이름을 쓰세요: {}\n", asked.join(", ")));
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::plain_word_rules;

    #[test]
    fn an_old_name_in_the_question_comes_with_its_new_name() {
        let rules = plain_word_rules("구성 드리프트 점검 결과와 원인 가설을 보여줘", false);
        assert!(rules.contains("\"구성 드리프트 점검\" = \"설정 변경 점검\""), "{rules}");
        assert!(rules.contains("\"원인 가설\" = \"추정 원인\""), "{rules}");
        // The longer name is taken, so the word inside it is not told a second time.
        assert!(!rules.contains("\"드리프트\" ="), "{rules}");
        assert!(plain_word_rules("드리프트 있어?", false).contains("\"드리프트\" = \"기준과 달라진 설정\""));
        assert!(!plain_word_rules("오늘 장애 있어?", false).contains("옛 이름"));
        assert!(!plain_word_rules("any drift?", true).contains('드'));
    }
}
