// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The inventory stores a resource under an ID whose first part is a hash of the subscription
//! (`scope-<hash>/resource-group/…`). Azure does not know that ID. What the model reads holds the ID of Azure
//! instead, and an answer never shows a command with the stored one.

use super::ParsedStreamRequest;
use crate::{db::DbHandle, repos::{chat::short_target, overview::connected_subscriptions}};
use serde_json::Value;

const HASH_CHARS: usize = 16;

/// The known subscriptions: the hash form and the ID of Azure.
#[derive(Clone, Debug, Default)]
pub(super) struct AzureIds(Vec<(String, String)>);

/// A stored ID in a text: where it starts, where its path ends, and its hash form.
struct Stored<'a> {
    from: usize,
    to: usize,
    scope: &'a str,
}

fn is_path(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '~')
}

/// The first stored ID at or after `start`. A link of the Console and a key such as `service-health:scope-…` need
/// the stored form, so they are none.
fn next_stored(text: &str, mut start: usize) -> Option<Stored<'_>> {
    while let Some(found) = text[start..].find("scope-") {
        let from = start + found;
        let digits = from + "scope-".len();
        start = digits;
        let Some(hash) = text.get(digits..digits + HASH_CHARS) else { continue };
        let end = digits + HASH_CHARS;
        let goes_on = text[end..].chars().next().is_some_and(|c| c != '/' && c != '.' && is_path(c) || c == '%' || c == ':');
        let before = text[..from].rsplit(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`')).next().unwrap_or_default();
        let inside_a_word = before.ends_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'));
        if !hash.bytes().all(|b| b.is_ascii_hexdigit()) || goes_on || inside_a_word || before.contains('?') || before.contains("](") {
            continue;
        }
        let path = text[from..].find(|c| !is_path(c)).map_or(text.len(), |len| from + len);
        let to = from + text[from..path].trim_end_matches('.').len();
        return Some(Stored { from, to, scope: &text[from..end] });
    }
    None
}

impl AzureIds {
    pub(super) async fn load(db: &DbHandle) -> Self {
        let known = connected_subscriptions(db).await.unwrap_or_default();
        Self(known.iter().filter_map(|one| Some((one["scope"].as_str()?.to_string(), one["id"].as_str()?.to_string()))).collect())
    }

    /// The text with the ID of Azure for every stored one of a known subscription. `unknown` writes the others.
    fn replaced(&self, text: &str, unknown: impl Fn(&str) -> String) -> String {
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        while let Some(stored) = next_stored(text, done) {
            out.push_str(&text[done..stored.from]);
            let whole = &text[stored.from..stored.to];
            done = stored.to;
            let Some((_, id)) = self.0.iter().find(|(scope, _)| scope.eq_ignore_ascii_case(stored.scope)) else {
                out.push_str(&unknown(whole));
                continue;
            };
            let rest = whole[stored.scope.len()..].replacen("/resource-group/", "/resourceGroups/", 1);
            let said = out.trim_end_matches(['"', '\'', ' ', '=']);
            // `/subscriptions/scope-…` and `--subscription scope-…` lack only the ID itself.
            if !(out.ends_with("subscriptions/") || rest.is_empty() && said.ends_with("--subscription")) {
                out.push_str("/subscriptions/");
            }
            out.push_str(id);
            out.push_str(&rest);
        }
        out.push_str(&text[done..]);
        out
    }

    /// For what the model reads. A resource of an unknown subscription is called by its name.
    fn for_model(&self, text: &str) -> String {
        self.replaced(text, short_target)
    }

    fn in_value(&self, value: &mut Value) {
        match value {
            Value::String(text) if text.contains("scope-") => *text = self.for_model(text),
            Value::Array(items) => items.iter_mut().for_each(|one| self.in_value(one)),
            Value::Object(map) => map.values_mut().for_each(|one| self.in_value(one)),
            _ => {}
        }
    }

    /// Writes the IDs of Azure into everything that the model takes names from, and into the names that the
    /// check of its answer allows.
    pub(super) fn give(&self, body: &mut Value, allowed: Option<&mut Vec<String>>) {
        for key in ["evidence_context", "conversation_history", "v_claim_input", "verification_context"] {
            if let Some(value) = body.get_mut(key) {
                self.in_value(value);
            }
        }
        for name in allowed.into_iter().flatten() {
            *name = self.for_model(name);
        }
    }

    /// The answer without a stored ID. A command that cannot get the ID of Azure is taken out, and the answer
    /// says so in its place.
    pub(super) fn in_answer(&self, answer: &str, english: bool) -> String {
        let text = self.replaced(answer, str::to_string);
        if next_stored(&text, 0).is_none() {
            return text;
        }
        let left_out = if english {
            "(A command was left out here because the ID of its subscription is not known. Open the resource in the Azure portal to do this step.)"
        } else {
            "(구독의 Azure ID를 알 수 없어 명령을 뺐습니다. 이 단계는 Azure 포털에서 해당 리소스를 열어 진행하세요.)"
        };
        let mut out: Vec<String> = Vec::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            let fence = line.trim_start();
            let fence = &fence[..fence.len() - fence.trim_start_matches('`').len()];
            if fence.len() < 3 {
                out.push(named(line, left_out));
                continue;
            }
            let (mut closing, mut block) = (None, Vec::new());
            for inner in lines.by_ref() {
                if inner.trim() == fence {
                    closing = Some(inner);
                    break;
                }
                block.push(inner);
            }
            let kept = without_stored(&block);
            let is_cut = kept.len() < block.len();
            if kept.iter().any(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#')) || !is_cut {
                out.push(line.to_string());
                out.extend(kept.iter().map(ToString::to_string));
                out.extend(closing.map(str::to_string));
            }
            if is_cut {
                let margin: String = line.chars().take_while(|c| c.is_whitespace()).collect();
                out.push(format!("{margin}{left_out}"));
            }
        }
        out.join("\n")
    }
}

/// The lines of a code block without each command that holds a stored ID, and without the comment above it.
fn without_stored<'a>(block: &[&'a str]) -> Vec<&'a str> {
    let mut kept: Vec<&str> = Vec::new();
    let mut at = 0;
    while at < block.len() {
        let more = block[at..].iter().take_while(|line| line.trim_end().ends_with(['\\', '`'])).count();
        let end = (at + more + 1).min(block.len());
        let command = &block[at..end];
        at = end;
        if command.iter().all(|line| next_stored(line, 0).is_none()) {
            kept.extend(command);
            continue;
        }
        while kept.last().is_some_and(|line| line.trim_start().starts_with('#')) {
            kept.pop();
        }
    }
    kept
}

/// A line outside of a code block: a command goes, and any other stored ID becomes the name of its resource.
fn named(line: &str, left_out: &str) -> String {
    if next_stored(line, 0).is_none() {
        return line.to_string();
    }
    if line.trim_start().starts_with("az ") {
        return left_out.to_string();
    }
    let none = AzureIds::default();
    line.split('`')
        .enumerate()
        .map(|(at, part)| {
            let is_command = at % 2 == 1 && part.trim_start().starts_with("az ") && next_stored(part, 0).is_some();
            (is_command, if is_command { left_out.to_string() } else { none.for_model(part) })
        })
        .enumerate()
        .fold(String::new(), |mut out, (at, (is_command, part))| {
            // The marks around a command go with it.
            if at > 0 && !is_command && !(out.ends_with(left_out)) {
                out.push('`');
            }
            out.push_str(&part);
            out
        })
}

impl ParsedStreamRequest {
    pub(super) fn answer_with_azure_ids(&self, answer: &str, english: bool) -> String {
        self.azure_ids.in_answer(answer, english)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::chat::parse_stream_request;
    use fdai_domain_core::conversation_grounding::{verify_answer_claims_full, VClaimInput};
    use serde_json::json;

    const KNOWN: &str = "scope-0123456789abcdef";
    const OTHER: &str = "scope-fedcba9876543210";
    const ID: &str = "00000000-0000-0000-0000-000000000001";

    fn ids() -> AzureIds {
        AzureIds(vec![(KNOWN.to_string(), ID.to_string())])
    }

    #[test]
    fn a_command_gets_the_id_of_azure() {
        let vault = "resource-group/rg-a/providers/microsoft.keyvault/vaults/kv-a";
        let real = format!("/subscriptions/{ID}/resourceGroups/rg-a/providers/microsoft.keyvault/vaults/kv-a");
        for command in [
            "az monitor diagnostic-settings list --resource {} --output table",
            "az monitor diagnostic-settings create --name d --resource \"{}\" --workspace w",
            "az role assignment create --assignee x --role Reader --scope '{}'",
            "az role assignment delete --assignee x --scope={}",
        ] {
            let answer = format!("확인하세요.\n\n```bash\n{}\n```\n끝.", command.replace("{}", &format!("{KNOWN}/{vault}")));
            assert_eq!(ids().in_answer(&answer, false), format!("확인하세요.\n\n```bash\n{}\n```\n끝.", command.replace("{}", &real)));
        }
        let one = |text: &str| ids().in_answer(text, false);
        assert_eq!(one(&format!("`az role assignment list --scope {KNOWN}`")), format!("`az role assignment list --scope /subscriptions/{ID}`"));
        assert_eq!(one(&format!("`az vm list --subscription \"{KNOWN}\"`")), format!("`az vm list --subscription \"{ID}\"`"));
        assert_eq!(one(&format!("--scope /subscriptions/{KNOWN}/resourceGroups/rg-a")), format!("--scope /subscriptions/{ID}/resourceGroups/rg-a"));
    }

    #[test]
    fn a_command_without_a_known_subscription_is_left_out() {
        let vault = format!("{OTHER}/resource-group/rg-a/providers/microsoft.keyvault/vaults/kv-a");
        let only = ids().in_answer(&format!("1. 확인\n   ```bash\n   # 진단 설정\n   az monitor diagnostic-settings list \\\n     --resource {vault}\n   ```\n2. 끝"), false);
        assert_eq!(only, "1. 확인\n   (구독의 Azure ID를 알 수 없어 명령을 뺐습니다. 이 단계는 Azure 포털에서 해당 리소스를 열어 진행하세요.)\n2. 끝");
        let two = ids().in_answer(&format!("```\naz keyvault show -n kv-a\n# who\naz role assignment list --scope {vault}\n```"), true);
        assert!(two.starts_with("```\naz keyvault show -n kv-a\n```\n(A command was left out"), "{two}");
        let inline = ids().in_answer(&format!("실행: `az lock list --resource {vault}` 다음 `{vault}`을 보세요."), false);
        assert!(!inline.contains(OTHER) && inline.starts_with("실행: (구독") && inline.ends_with(" 다음 `kv-a (rg-a)`을 보세요."), "{inline}");
    }

    #[test]
    fn links_and_keys_of_the_console_keep_their_id() {
        for text in [
            format!("[kv-a](/governance/ontology?item={OTHER}%2Fresource-group%2Frg-a)"),
            format!("[kv-a](/governance/ontology?item={KNOWN}/resource-group/rg-a)"),
            format!("service-health:{KNOWN}:0a1b"),
            String::from("scope-check scope-1 telescope-0123456789abcdef"),
        ] {
            assert_eq!(ids().in_answer(&text, false), text);
        }
    }

    #[test]
    fn the_model_reads_the_id_of_azure_and_may_write_it() {
        let stored = format!("{KNOWN}/resource-group/rg-a/providers/microsoft.keyvault/vaults/kv-a");
        let unknown = format!("{OTHER}/resource-group/rg-b/providers/microsoft.keyvault/vaults/kv-b");
        let mut allowed = vec![String::from("kv-a"), stored.clone(), unknown.clone()];
        let mut body = json!({
            "selected_node": stored,
            "evidence_context": format!("- {stored} | {unknown}"),
            "conversation_history": [{"role": "assistant", "content": format!("--resource {stored}")}],
            "verification_context": {"allowed_identifiers": allowed},
        });
        ids().give(&mut body, Some(&mut allowed));
        let real = format!("/subscriptions/{ID}/resourceGroups/rg-a/providers/microsoft.keyvault/vaults/kv-a");
        assert_eq!(body["selected_node"], stored);
        assert_eq!(body["evidence_context"], format!("- {real} | kv-b (rg-b)"));
        assert_eq!(body["conversation_history"][0]["content"], format!("--resource {real}"));
        assert_eq!(body["verification_context"]["allowed_identifiers"], json!(["kv-a", real, "kv-b (rg-b)"]));

        // A rewrite names the allowed identifiers to the model. This is how the stored ID came into its commands.
        let check = VClaimInput { epistemic_mode: String::from("observed_fact"), allowed_identifiers: allowed, expected_language_en: Some(false), ..VClaimInput::default() };
        let good = verify_answer_claims_full(&check, &format!("진단 설정을 확인하세요.\n```bash\naz monitor diagnostic-settings list --resource {real}\n```"));
        assert!(good.passed, "{:?}", good.violations);
        let wrong = verify_answer_claims_full(&check, "`vm-prod-web-01`이 꺼져 있습니다.");
        assert!(!wrong.passed && wrong.retry_guidance.contains(&real) && !wrong.retry_guidance.contains("scope-"), "{}", wrong.retry_guidance);
    }

    #[test]
    fn a_finished_answer_holds_the_id_of_azure() {
        let mut req = parse_stream_request(&json!({"message": "kv-a에 접근하면 403이 나는데 왜 그래?"}));
        req.azure_ids = ids();
        let upstream = crate::domains::chat::UpstreamStreamResult {
            reachable: true, status: 200, model: None, source: None, usage: None, verification: None, prompt: None, elapsed_ms: 1,
            answer: Some(format!("확인하세요.\n```bash\naz monitor diagnostic-settings list --resource {KNOWN}/resource-group/rg-a/providers/microsoft.keyvault/vaults/kv-a\n```")),
        };
        let bundle = crate::domains::chat::build_chat_turn_bundle_with_timings_and_focus(&req, &upstream, None, None, 0, None);
        assert!(bundle.answer_text.contains(&format!("--resource /subscriptions/{ID}/resourceGroups/rg-a/providers/")) && !bundle.answer_text.contains(KNOWN), "{}", bundle.answer_text);
    }
}
