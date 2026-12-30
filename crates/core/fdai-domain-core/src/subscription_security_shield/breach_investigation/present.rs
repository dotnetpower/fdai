// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a report adds to the cases: how urgent they are, which belong together, a sentence that anyone
//! understands, and how each step is done.

use std::collections::{BTreeMap, BTreeSet};

use super::facts::FactStore;
use super::{
    Case, Incident, KeyReplacement, KeyState, Label, Link, LinkState, NormalReason, Priority, RemediationState, StepGuide, Topic, Verdict,
};

/// Reasons that make an identity a suspect.
const SUSPECT_CODES: [&str; 5] = ["identity_compromised", "identity_suspected", "many_secrets_after_new_right", "prepared_by_suspect", "same_address_as_suspect"];

fn has(c: &Case, code: &str) -> bool {
    c.reasons.iter().any(|r| r.code == code)
}

fn by_suspect(c: &Case) -> bool {
    SUSPECT_CODES.iter().any(|code| has(c, code))
}

/// How soon people have to act, and the code of why.
pub(super) fn priority_of(c: &Case) -> (Priority, &'static str) {
    let is_wide = has(c, "subscription_canceled") || has(c, "access_elevated");
    // A step that nobody can prove counts as open.
    let is_fixed = matches!(c.remediation.state, RemediationState::Done | RemediationState::NotNeeded);
    match c.verdict {
        Verdict::ConfirmedBreach | Verdict::Suspected if is_wide && !is_fixed => (Priority::P1, "whole_tenant_at_risk"),
        Verdict::ConfirmedBreach | Verdict::Suspected if has(c, "calls_go_on") => (Priority::P1, "attacker_may_be_active"),
        Verdict::ConfirmedBreach if !is_fixed => (Priority::P1, "breach_confirmed_and_open"),
        Verdict::ConfirmedBreach => (Priority::P2, "breach_confirmed_but_fixed"),
        Verdict::Suspected if !is_fixed => (Priority::P2, "suspected_and_open"),
        Verdict::Suspected => (Priority::P3, "suspected_but_fixed"),
        Verdict::NeedsReview if is_wide => (Priority::P2, "rare_change_of_wide_effect"),
        Verdict::NeedsReview => (Priority::P3, "not_reviewed_yet"),
        Verdict::Attempt if by_suspect(c) => (Priority::P3, "attempt_by_suspect"),
        Verdict::Attempt | Verdict::Response | Verdict::PresumedNormal => (Priority::P4, "no_work_left"),
    }
}

fn root(parent: &mut Vec<usize>, mut n: usize) -> usize {
    while parent[n] != n {
        parent[n] = parent[parent[n]];
        n = parent[n];
    }
    n
}

/// Gives cases with the same people, or with a common suspect behind them, one ID. The ID of an
/// earlier judgement stays, also when an older case is found later.
pub(super) fn group_incidents(cases: &mut [Case], previous: &[Case]) {
    let mut parent: Vec<usize> = (0..cases.len()).collect();
    let mut first: BTreeMap<String, usize> = BTreeMap::new();
    for (n, c) in cases.iter().enumerate() {
        if c.verdict == Verdict::PresumedNormal {
            continue;
        }
        let mut keys = vec![format!("case:{}", c.id)];
        if c.verdict != Verdict::Response && !c.actor.id.is_empty() {
            // Who repairs something is not part of the event for everything else that they do.
            keys.push(format!("identity:{}", c.actor.id));
        }
        for r in &c.reasons {
            keys.extend(r.values.get("suspect").map(|s| format!("identity:{s}")));
            keys.extend(r.values.get("cases").into_iter().flat_map(|list| list.split(',').map(|id| format!("case:{id}"))));
        }
        if matches!(c.verdict, Verdict::ConfirmedBreach | Verdict::Suspected) && !c.resource_id.is_empty() {
            keys.push(format!("resource:{}", c.resource_id));
        }
        for key in keys {
            match first.get(&key) {
                Some(other) => {
                    let (a, b) = (root(&mut parent, n), root(&mut parent, *other));
                    parent[a.max(b)] = a.min(b);
                }
                None => {
                    first.insert(key, n);
                }
            }
        }
    }
    let earlier: BTreeMap<&str, &Case> = previous.iter().filter(|c| !c.incident_id.is_empty()).map(|c| (c.id.as_str(), c)).collect();
    // `group -> (is new, first act, ID)`: a known ID comes before a new one, then the oldest.
    let mut names: BTreeMap<usize, (bool, i64, String)> = BTreeMap::new();
    for n in 0..cases.len() {
        if cases[n].verdict == Verdict::PresumedNormal {
            continue;
        }
        let name = match earlier.get(cases[n].id.as_str()) {
            Some(old) => (false, old.first_ms, old.incident_id.clone()),
            None => (true, cases[n].first_ms, cases[n].id.clone()),
        };
        let group = root(&mut parent, n);
        let known = names.entry(group).or_insert_with(|| name.clone());
        if name < *known {
            *known = name;
        }
    }
    // Cases that no longer belong together must not keep one ID.
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut ids: BTreeMap<usize, String> = BTreeMap::new();
    for (group, (_, _, name)) in names {
        ids.insert(group, if taken.insert(name.clone()) { name } else { cases[group].id.clone() });
    }
    for n in 0..cases.len() {
        let group = root(&mut parent, n);
        cases[n].incident_id = ids.get(&group).cloned().unwrap_or_default();
    }
}

fn links_of(c: &Case, out: &mut BTreeSet<Link>) {
    if c.resource_id.is_empty() || matches!(c.topic, Topic::Countermeasure | Topic::UnfamiliarSignIn) {
        return;
    }
    let who = format!("identity:{}", c.actor.id);
    let what = format!("resource:{}", c.resource_id);
    let mut add = |from: &str, to: &str, via: &str, state: LinkState| {
        out.insert(Link { from: from.to_string(), to: to.to_string(), via: via.to_string(), state, case_id: c.id.clone() });
    };
    let state = if c.succeeded > 0 { LinkState::Used } else if c.refused > 0 { LinkState::Blocked } else { LinkState::Unknown };
    add(&who, &what, "management", state);
    if c.succeeded == 0 {
        return;
    }
    let is_closed = c.remediation.state == RemediationState::Done;
    match c.topic {
        Topic::SecretExposure => {
            if let Some(r) = c.reasons.iter().find(|r| r.code == "first_use_after_read") {
                let from = r.values.get("address").map_or_else(|| who.clone(), |a| format!("address:{a}"));
                add(&from, &what, "key", LinkState::Used);
            }
            add(&who, &what, "key", if is_closed {
                LinkState::Blocked
            } else if c.unknowns.iter().any(|u| u == "use_of_the_key_not_visible") {
                LinkState::Unknown
            } else {
                LinkState::Reachable
            });
        }
        // Azure keeps no record of a download, so an open link may have been used.
        Topic::TemporaryAccess => add(&who, &what, "disk_link", if is_closed { LinkState::Blocked } else { LinkState::Unknown }),
        Topic::RoleAssignment => {
            let principal = c.reasons.iter().find(|r| r.code == "role_given").and_then(|r| r.values.get("principal"));
            if let Some(p) = principal.filter(|p| !p.is_empty()) {
                let scope = scope_of_assignment(&c.resource_id);
                add(&format!("identity:{p}"), &format!("resource:{scope}"), "role", if is_closed { LinkState::Blocked } else { LinkState::Reachable });
            }
        }
        Topic::IdentityCredential => add(&who, &what, "credential", if is_closed { LinkState::Blocked } else { LinkState::Reachable }),
        _ => {}
    }
}

/// Place where a role was given. An empty text is the tenant root.
fn scope_of_assignment(id: &str) -> &str {
    id.split_once("/providers/microsoft.authorization/roleassignments/").map_or(id, |(scope, _)| scope)
}

#[must_use]
pub fn incidents_of(cases: &[Case]) -> Vec<Incident> {
    let mut groups: BTreeMap<&str, Vec<&Case>> = BTreeMap::new();
    for c in cases.iter().filter(|c| !c.incident_id.is_empty()) {
        groups.entry(&c.incident_id).or_default().push(c);
    }
    let mut out: Vec<Incident> = groups
        .into_iter()
        .map(|(id, mut group)| {
            group.sort_by(|a, b| (a.priority, a.first_ms, &a.id).cmp(&(b.priority, b.first_ms, &b.id)));
            let mut links = BTreeSet::new();
            group.iter().for_each(|c| links_of(c, &mut links));
            Incident {
                id: id.to_string(),
                priority: group.iter().map(|c| c.priority).min().unwrap_or_default(),
                verdict: group.iter().map(|c| c.verdict).min().unwrap_or(Verdict::NeedsReview),
                first_ms: group.iter().map(|c| c.first_ms).min().unwrap_or(0),
                last_ms: group.iter().map(|c| c.last_ms).max().unwrap_or(0),
                case_ids: group.iter().map(|c| c.id.clone()).collect(),
                links: links.into_iter().collect(),
            }
        })
        .collect();
    out.sort_by(|a, b| (a.priority, core::cmp::Reverse(a.last_ms), &a.id).cmp(&(b.priority, core::cmp::Reverse(b.last_ms), &b.id)));
    out
}

/// State of the keys that somebody read without it being normal work.
#[must_use]
pub fn key_states(cases: &[Case], store: &FactStore, request_logs: &BTreeSet<String>) -> Vec<KeyState> {
    let mut latest: BTreeMap<&str, &Case> = BTreeMap::new();
    for c in cases.iter().filter(|c| c.topic == Topic::SecretExposure && c.succeeded > 0 && !c.remediation.steps.is_empty()) {
        // A replacement has to come after the last read of all.
        let entry = latest.entry(&c.resource_id).or_insert(c);
        if c.last_ms > entry.last_ms {
            *entry = c;
        }
    }
    latest
        .into_iter()
        .map(|(resource, c)| KeyState {
            resource_id: resource.to_string(),
            last_read_ms: c.last_ms,
            use_is_visible: request_logs.contains(resource),
            last_used_ms: store.facts().filter(|f| f.is_use_of_a_key() && f.resource == resource).map(|f| f.last_ms).max(),
            keys: c
                .remediation
                .steps
                .iter()
                .filter(|s| matches!(s.code.as_str(), "first_key_replaced" | "second_key_replaced" | "secret_replaced"))
                .map(|s| KeyReplacement { code: s.code.clone(), state: s.state, replaced_at_ms: s.done_at_ms })
                .collect(),
        })
        .collect()
}

fn both(ko: impl Into<String>, en: impl Into<String>) -> Label {
    Label { ko: ko.into(), en: en.into() }
}

/// Short name of a resource, as people know it.
fn short_name(resource: &str) -> String {
    let resource = scope_of_assignment(resource);
    resource.rsplit('/').find(|p| !p.is_empty()).unwrap_or("/").to_string()
}

/// What happened, in the forms that the sentences need.
struct Phrase {
    /// Heading: `ko` and `en`.
    noun: (&'static str, &'static str),
    /// Korean: what comes before `했`. English: past, and infinitive.
    ko: String,
    en: (String, String),
}

fn phrase_of(c: &Case, name: &str) -> Phrase {
    let times = c.succeeded.max(1);
    let p = |noun, ko: String, past: String, infinitive: String| Phrase { noun, ko, en: (past, infinitive) };
    match c.topic {
        Topic::SecretExposure => p(("비밀 값 조회", "Secret read"), format!("{name}의 비밀 값을 {times}번 조회"), format!("read the secrets of {name} (times: {times})"), format!("read the secrets of {name}")),
        Topic::TemporaryAccess => p(("디스크 임시 접근 발급", "Temporary disk access issued"), format!("{name} 디스크의 내용을 내려받을 수 있는 임시 접근을 발급"), format!("issued a temporary link to the disk {name}"), format!("issue a temporary link to the disk {name}")),
        Topic::RoleAssignment => p(("역할 부여", "Role given"), format!("{name}에서 다른 계정에 역할을 부여"), format!("gave a role on {name} to another account"), format!("give a role on {name} to another account")),
        Topic::AiAccount => p(("AI 계정 생성", "AI account created"), format!("AI 계정 {name}의 생성을 완료"), format!("created the AI account {name}"), format!("create the AI account {name}")),
        Topic::RemoteCommand => p(("원격 명령 실행", "Remote command"), format!("{name}에서 원격 명령을 실행"), format!("ran a remote command on {name}"), format!("run a remote command on {name}")),
        Topic::IdentityCredential if c.remediation.steps.iter().any(|s| s.code == "app_secrets_replaced") => p(
            ("앱의 비밀 교체 필요", "Application secrets to replace"), String::from("의심되는 작업을 하는 동안 자신의 비밀을 계속 사용"),
            String::from("kept working with its own secrets while it was under suspicion"), String::from("work with its own secrets"),
        ),
        Topic::IdentityCredential => p(("앱이나 관리 ID에 비밀 추가", "Credential added to an identity"), format!("{name}에 비밀이나 연합 자격 증명을 추가"), format!("added a secret or trusted issuer to {name}"), format!("add a secret or trusted issuer to {name}")),
        Topic::BulkRead => p(("비밀 값 대량 조회", "Many secrets read"), String::from("하루 동안 많은 리소스의 비밀 값을 조회"), String::from("read the secrets of many resources within a day"), String::from("read the secrets of many resources")),
        Topic::Countermeasure => p(("대응 조치", "Countermeasure"), format!("{name}에 조치를 수행"), format!("took action on {name}"), format!("take action on {name}")),
        Topic::UnfamiliarSignIn => p(("처음 보는 네트워크의 로그인", "Sign-in from a new network"), String::from("처음 보는 네트워크에서 로그인"), String::from("signed in from a network that is new for this account"), String::from("sign in from a new network")),
        Topic::ControlChange => {
            const CHANGES: &[(&str, (&str, &str), &str, &str, &str)] = &[
                ("replaced_by_suspect", ("의심 계정의 키 교체", "Key replaced by a suspect"), "의 키를 교체", "replaced a key of", "replace a key of"),
                ("subscription_canceled", ("구독 취소", "Subscription canceled"), " 구독을 취소", "canceled the subscription", "cancel the subscription"),
                ("access_elevated", ("전체 관리 권한 획득", "Access elevated"), "의 전체 관리 권한을 획득", "took the right to manage everything under", "take the right to manage everything under"),
                ("policy_changed", ("차단 정책 변경", "Policy changed"), " 정책을 변경", "changed the policy", "change the policy"),
                ("quota_changed", ("할당량 변경", "Quota changed"), "의 할당량을 변경", "changed the quota of", "change the quota of"),
                ("model_deployed", ("AI 모델 배포 변경", "AI model deployment changed"), " 모델 배포를 변경", "changed the model deployment", "change the model deployment"),
                ("publishing_access_opened", ("앱 관리 사이트 접속", "App management site opened"), "의 관리 사이트 접속을 허용하거나 사용", "opened or used the management site of", "open or use the management site of"),
            ];
            CHANGES.iter().find(|(code, ..)| has(c, code)).map_or_else(
                || p(("보호 설정 변경", "Protection changed"), format!("{name}의 설정을 변경"), format!("changed a setting of {name}"), format!("change a setting of {name}")),
                |(_, noun, ko, past, infinitive)| p(*noun, format!("{name}{ko}"), format!("{past} {name}"), format!("{infinitive} {name}")),
            )
        }
    }
}

/// Adds the title, the sentence, and how each step is done.
pub fn describe(c: &mut Case) {
    let name = match c.topic {
        _ if c.resource_id.is_empty() => String::new(),
        _ => short_name(&c.resource_id),
    };
    let what = phrase_of(c, &name);
    let tail = |sep: &str| if name.is_empty() || c.topic == Topic::UnfamiliarSignIn { String::new() } else { format!("{sep}{name}") };
    let (try_ko, try_en) = if c.verdict == Verdict::Attempt { (" 시도", " (attempt)") } else { ("", "") };
    c.title = Some(both(format!("{}{try_ko}{}", what.noun.0, tail(": ")), format!("{}{try_en}{}", what.noun.1, tail(": "))));

    let shown = if c.actor.name.is_empty() { &c.actor.id } else { &c.actor.name };
    let (who_ko, who_en) = if c.actor.is_known() { (format!("{shown} 계정이"), shown.clone()) } else { (String::from("기록에 이름이 없는 누군가가"), String::from("Somebody whom the record does not name")) };
    let (ko, (past, infinitive)) = (&what.ko, &what.en);
    c.summary = Some(match c.verdict {
        Verdict::ConfirmedBreach => both(format!("{who_ko} {ko}했으며, 이 계정은 탈취된 것으로 확인됐습니다."), format!("{who_en} {past}, and this account is confirmed as taken over.")),
        Verdict::Suspected => both(format!("{who_ko} {ko}했으며, 공격으로 의심됩니다."), format!("{who_en} {past}, and an attack is suspected.")),
        Verdict::Attempt if has(c, "azure_refused") => both(format!("{who_ko} {ko}하려 했지만 Azure가 거부했습니다."), format!("{who_en} tried to {infinitive}, but Azure refused it.")),
        Verdict::Attempt => both(format!("{who_ko} {ko}하려 했지만 오류로 끝났습니다."), format!("{who_en} tried to {infinitive}, but it ended with an error.")),
        Verdict::NeedsReview => both(format!("{who_ko} {ko}했으며, 정상 업무인지 확인해야 합니다."), format!("{who_en} {past}, and somebody has to check whether this is normal work.")),
        Verdict::Response => both(format!("{who_ko} {ko}했으며, 앞서 찾은 항목에 대한 조치입니다."), format!("{who_en} {past}, which answers an earlier case.")),
        Verdict::PresumedNormal => {
            let (k, e) = match c.normal_reason {
                Some(NormalReason::Automation) => ("자동화 작업으로", "automation"),
                Some(NormalReason::Backup) => ("백업으로", "a backup"),
                Some(NormalReason::Service) => ("Azure 서비스의 작업으로", "work of an Azure service"),
                Some(NormalReason::User) | None => ("평소 업무로", "usual work"),
            };
            both(format!("{who_ko} {ko}했으며, {k} 추정됩니다."), format!("{who_en} {past}, which is probably {e}."))
        }
    });
    if c.verdict == Verdict::Attempt && c.topic == Topic::SecretExposure {
        // "Three times" would sound like three successes.
        let (k, e) = if has(c, "azure_refused") { ("Azure가 거부했습니다", "Azure refused it") } else { ("오류로 끝났습니다", "it ended with an error") };
        c.summary = Some(both(format!("{who_ko} {name}의 비밀 값을 조회하려 했지만 {k}."), format!("{who_en} tried to {infinitive}, but {e}.")));
    }
    let (resource, operation) = (c.resource_id.clone(), c.evidence.iter().find(|e| e.resource_id == c.resource_id).map(|e| e.operation.clone()).unwrap_or_default());
    let app = c.actor.id.clone();
    for s in &mut c.remediation.steps {
        s.guide = guide(&s.code, &resource, &operation, &app);
    }
}

/// A value inside a command. Names that a shell could read as something else give no command at all.
fn quoted(value: &str) -> Option<String> {
    let is_plain = !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '(' | ')'));
    is_plain.then(|| format!("'{value}'"))
}

/// Value behind `/<name>/` in a resource ID.
fn part<'a>(id: &'a str, name: &str) -> Option<&'a str> {
    let mut parts = id.split('/');
    parts.by_ref().find(|p| *p == name)?;
    parts.next().filter(|v| !v.is_empty())
}

fn place(id: &str) -> Option<String> {
    Some(format!("--resource-group {} --subscription {}", quoted(part(id, "resourcegroups")?)?, quoted(part(id, "subscriptions")?)?))
}

/// Command that replaces the first or second key, or the only one.
fn replace_command(resource: &str, second: bool) -> Option<String> {
    let pick = |a: &'static str, b: &'static str| if second { b } else { a };
    let named = |kind: &str| part(resource, kind).and_then(quoted);
    let whole = quoted(resource)?;
    if let Some(n) = named("storageaccounts") {
        return Some(format!("az storage account keys renew --account-name {n} --key {} {}", pick("key1", "key2"), place(resource)?));
    }
    if resource.contains("/microsoft.cognitiveservices/accounts/") {
        return Some(format!("az cognitiveservices account keys regenerate --name {} --key-name {} {}", named("accounts")?, pick("Key1", "Key2"), place(resource)?));
    }
    if let Some(n) = named("registries") {
        return Some(format!("az acr credential renew --name {n} --password-name {} {}", pick("password", "password2"), place(resource)?));
    }
    if resource.contains("/databaseaccounts/") {
        return Some(format!("az cosmosdb keys regenerate --ids {whole} --key-kind {}", pick("primary", "secondary")));
    }
    if let Some(n) = named("searchservices") {
        return Some(format!("az search admin-key renew --service-name {n} --key-kind {} {}", pick("primary", "secondary"), place(resource)?));
    }
    if resource.contains("/microsoft.cache/redis/") {
        return Some(format!("az redis regenerate-keys --ids {whole} --key-type {}", pick("Primary", "Secondary")));
    }
    // Rules of a namespace; those of a single hub or queue have commands of their own.
    if let (Some(_), Some(kind)) = (named("authorizationrules"), [("microsoft.eventhub", "eventhubs"), ("microsoft.servicebus", "servicebus")].iter().find(|(k, _)| resource.contains(k))) {
        let is_of_namespace = resource.split('/').rev().nth(3) == Some("namespaces");
        return is_of_namespace.then(|| format!("az {} namespace authorization-rule keys renew --ids {whole} --key {}", kind.1, pick("PrimaryKey", "SecondaryKey")));
    }
    if resource.contains("/microsoft.network/connections/") {
        return Some(format!("az network vpn-connection shared-key reset --ids {whole} --key-length 128"));
    }
    if let Some(n) = named("managedclusters") {
        return Some(format!("az aks rotate-certs --name {n} {}", place(resource)?));
    }
    None
}

fn guide(code: &str, resource: &str, operation: &str, app: &str) -> Option<StepGuide> {
    let whole = quoted(resource);
    let in_record = both("교체나 삭제가 Azure 활동 로그에 남으면 FDAI가 완료로 바꿉니다.", "FDAI marks it as done when the Azure Activity Log shows it.");
    let not_back = both("되돌릴 수 없습니다. 이전 값은 다시 쓸 수 없습니다.", "It cannot be undone. The old value never works again.");
    let (command, impact, undo, verify) = match code {
        "first_key_replaced" | "second_key_replaced" => (
            replace_command(resource, code == "second_key_replaced"),
            both("이 키를 쓰는 앱은 바로 접속이 끊깁니다. 먼저 앱을 다른 키나 Entra 인증으로 바꾸세요. 저장소 계정 키를 바꾸면 그 키로 만든 SAS도 함께 끊깁니다.", "Applications that use this key lose access at once. Move them to the other key or to Entra sign-in first. For a storage account, every SAS made with the key stops too."),
            not_back, in_record,
        ),
        "secret_replaced" => {
            let is_cluster = resource.contains("/managedclusters/");
            let impact = if is_cluster {
                both("AKS 인증서를 모두 새로 만듭니다. 최대 30분 동안 클러스터를 쓰지 못할 수 있고, 모든 사용자가 자격 증명을 다시 받아야 합니다.", "All certificates of the cluster are made new. The cluster can be down for up to 30 minutes, and every user has to fetch the credentials again.")
            } else if resource.contains("/microsoft.network/connections/") {
                both("상대편 VPN 장비에도 새 키를 넣을 때까지 연결이 끊깁니다.", "The connection is down until the VPN device on the other side has the new key too.")
            } else {
                both("이 비밀 값을 쓰는 앱과 사람은 새 값을 받을 때까지 접속하지 못합니다.", "Applications and people who use this secret lose access until they have the new one.")
            };
            (replace_command(resource, false), impact, not_back, if operation.contains("publish") || is_cluster || resource.contains("/connections/") { in_record } else {
                both("이 서비스는 교체 기록이 남지 않습니다. 담당자가 직접 확인해야 합니다.", "This service leaves no record of a replacement. The owner has to confirm it.")
            })
        }
        "every_key_replaced" => (
            None, both("리소스별 항목의 영향을 확인하세요.", "See the impact in the case of each resource."), not_back,
            both("리소스별 항목이 모두 완료되면 완료로 바뀝니다.", "It is done when the case of every resource is done."),
        ),
        "access_revoked" => {
            let kind = [("/disks/", "disk"), ("/snapshots/", "snapshot")].iter().find(|(k, _)| resource.contains(k)).map(|(_, v)| *v);
            (
                kind.zip(whole).map(|(kind, id)| format!("az {kind} revoke-access --ids {id}")),
                both("진행 중인 내려받기가 끊깁니다. 백업이나 내보내기가 진행 중인지 먼저 확인하세요.", "Downloads in progress stop. Check first that no backup or export is running."),
                both("필요하면 임시 접근을 다시 발급할 수 있습니다.", "Temporary access can be issued again."), in_record,
            )
        }
        "role_removed" => (
            whole.map(|id| format!("az role assignment delete --ids {id}")),
            both("이 역할을 받은 계정이 그 범위에서 할 수 있던 일을 못 하게 됩니다.", "The account loses what this role allowed in its scope."),
            both("같은 계정에 같은 역할을 다시 부여할 수 있습니다.", "The same role can be given again."), in_record,
        ),
        "account_removed" => (
            part(resource, "accounts").and_then(quoted).zip(place(resource)).map(|(n, place)| format!("az cognitiveservices account delete --name {n} {place}")),
            both("이 AI 계정과 모델 배포를 쓰는 앱이 멈춥니다. 실제 업무에 쓰는지 먼저 확인하세요.", "Applications that use this AI account and its models stop. Check first whether real work uses it."),
            both("삭제 후 48시간 안에는 복구할 수 있습니다.", "It can be recovered within 48 hours."), in_record,
        ),
        "credential_removed" => {
            let federated = part(resource, "federatedidentitycredentials").and_then(quoted).zip(part(resource, "userassignedidentities").and_then(quoted)).zip(place(resource))
                .map(|((n, identity), place)| format!("az identity federated-credential delete --name {n} --identity-name {identity} {place}"));
            // An application can hold many secrets; the list shows which one is new.
            let of_app = (!resource.contains('/')).then_some(whole).flatten().map(|id| format!("az ad app credential list --id {id}"));
            (
                federated.or(of_app), both("이 자격 증명으로 로그인하는 배포나 앱이 멈춥니다. 앱은 목록에서 새로 추가된 것만 골라 지우세요.", "Deployments and applications that sign in with it stop. For an application, remove only the entry that was added."),
                both("새 자격 증명을 다시 추가할 수 있습니다.", "A new credential can be added."),
                both("삭제가 활동 로그나 Entra 감사 기록에 남으면 FDAI가 완료로 바꿉니다.", "FDAI marks it as done when the Activity Log or the Entra audit log shows the removal."),
            )
        }
        "app_secrets_replaced" => (
            quoted(app).map(|id| format!("az ad app credential reset --id {id}")),
            both("앱의 기존 비밀이 모두 지워지고 새 비밀이 하나 만들어집니다. 앱에 새 비밀을 넣을 때까지 로그인하지 못합니다. 관리 ID에는 쓸 수 없습니다.", "All secrets of the application are removed and one new secret is made. The application cannot sign in until it has the new one. It does not work for a managed identity."),
            not_back, both("Entra 감사 기록에서 비밀 삭제가 확인되면 FDAI가 완료로 바꿉니다.", "FDAI marks it as done when the Entra audit log shows that the secrets were removed."),
        ),
        "machine_checked" => (
            None, both("점검만 하면 영향이 없습니다. 의심되면 격리를 먼저 검토하세요.", "Checking has no impact. When in doubt, consider isolating it first."),
            both("되돌릴 것이 없습니다.", "There is nothing to undo."),
            both("명령 내용은 기록에 없으므로 담당자가 서버에서 직접 확인해야 합니다.", "The command itself is not on record, so the owner has to check on the machine."),
        ),
        "change_reverted" => (
            None, both("되돌리면 그 변경에 기대는 작업이 막힐 수 있습니다. 변경한 사람에게 먼저 확인하세요.", "Work that relies on the change can be blocked. Ask the person who made it first."),
            both("같은 변경을 다시 할 수 있습니다.", "The change can be made again."),
            both("담당자가 현재 설정을 보고 확인해야 합니다.", "The owner has to look at the current setting."),
        ),
        "user_asked" => (
            None, both("영향이 없습니다.", "No impact."), both("되돌릴 것이 없습니다.", "There is nothing to undo."),
            both("본인이 로그인한 것이 맞는지 메일이 아닌 다른 방법으로 확인하세요.", "Confirm with the user, not by mail, that the sign-in was theirs."),
        ),
        _ => return None,
    };
    Some(StepGuide { command: command.unwrap_or_default(), impact, undo, verify })
}
