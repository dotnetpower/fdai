// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells people when an identity of FDAI lost a role in Azure.
//!
//! Without the role the screens only get emptier, and nobody learns why. Every full read compares the roles
//! of the identities of FDAI with the read before. Only a role that the Console can give back counts. Azure
//! itself has to confirm the loss, because Resource Graph can answer late. What went away with its resource,
//! or what a wider scope still grants, is no loss. The first read only takes note.
//!
//! A subscription that can no longer be read returns nothing, and no error. There Azure is asked for the
//! subscription: a refusal says that Core lost its role, and an unknown subscription was deleted.
//!
//! The screen for missing permissions of the Console reads `lost` from the same record for a week.
use super::*;
use crate::realtime_admin_alert_bridge::AdminAlertSignal;
use fdai_contracts::digest::now_unix_secs_i64;

const KEY: &str = "runtime:azure-inventory:own-rights:v1";
/// The Console offers a lost role for as long.
const LOST_KEPT_MS: i64 = 7 * 86_400_000;
/// Azure is asked about each of them, one after another.
const MOST_CHECKS: usize = 40;
/// The rest keeps its message without an end.
const MOST_LOST: usize = 100;
const READER: &str = "acdd72a7-3385-48ef-bd42-f606fba81ae7";
pub(super) const ACTION: &str = "give_own_right_back";

/// ID and name of the roles that the Console can give, and what does not work without them.
const ROLES: [(&str, &str, &str, &str); 20] = [
    (READER, "Reader", "리소스를 읽지 못합니다.", "FDAI cannot read the resources there."),
    ("43d0d8ad-25c7-4714-9337-8ba259a9fe05", "Monitoring Reader", "지표와 알림을 읽지 못합니다.", "FDAI cannot read metrics and alerts there."),
    ("39bc4728-0917-49c7-9d2c-d95423bc2eb4", "Security Reader", "Defender for Cloud의 결과를 읽지 못합니다.", "FDAI cannot read the findings of Defender for Cloud there."),
    ("73c42c96-874c-492b-b04d-ab87d138a893", "Log Analytics Reader", "로그를 읽지 못합니다.", "FDAI cannot read logs there."),
    ("72fafb9e-0641-4937-9268-a91bfd8191a3", "Cost Management Reader", "비용을 읽지 못합니다.", "FDAI cannot read costs there."),
    ("7f951dda-4ed3-4680-a7ca-43fe172d538d", "AcrPull", "이미지를 받지 못해 다시 시작할 때 멈출 수 있습니다.", "Images cannot be pulled, so a restart can fail."),
    ("4633458b-17de-408a-b874-0445c86b69e6", "Key Vault Secrets User", "Key Vault에 저장한 값을 읽지 못합니다.", "FDAI cannot read its stored secrets."),
    ("b86a8fe4-44ce-4948-aee5-eccb2c155cd7", "Key Vault Secrets Officer", "설정 화면에서 입력한 값을 Key Vault에 저장하지 못합니다.", "Secrets entered in the settings cannot be saved."),
    ("5e0bd9bd-7b93-4f28-af87-19fc36ad61bd", "Cognitive Services OpenAI User", "AI가 답하지 못합니다.", "AI cannot answer."),
    ("a001fd3d-188f-4b5d-821b-7da978bf7442", "Cognitive Services OpenAI Contributor", "AI 모델을 만들거나 바꾸지 못합니다.", "AI models cannot be created or changed."),
    ("87a39d53-fc1b-424a-814c-f7e04687dc9e", "Logic App Contributor", "메일 연결을 설정하지 못합니다.", "The mail connection cannot be set up."),
    ("a235d3ee-5935-4cfb-8cc5-a3303ad5995e", "Storage File Data SMB MI Admin", "공유 파일을 읽고 쓰지 못합니다.", "Shared files cannot be read or written."),
    ("358470bc-b998-42bd-ab17-a7e34c199c0f", "Container Apps Contributor", "FDAI를 업데이트하지 못합니다.", "FDAI cannot be updated."),
    ("4e3d2b60-56ae-4dc6-a233-09c8e5a82e68", "Container Apps Jobs Contributor", "FDAI를 업데이트하지 못합니다.", "FDAI cannot be updated."),
    ("f1a07417-d97a-45cb-824c-7a7467783830", "Managed Identity Operator", "FDAI를 업데이트하지 못합니다.", "FDAI cannot be updated."),
    ("577a9874-89fd-4f24-9dbd-b5034d0ad23a", "Container Registry Data Importer and Data Reader", "새 버전의 이미지를 가져오지 못합니다.", "Images of a new version cannot be imported."),
    ("4abbcc35-e782-43d8-92c5-2d3f1bd2253f", "Azure Kubernetes Service Cluster User Role", "클러스터 안쪽을 읽지 못합니다.", "FDAI cannot read inside the cluster."),
    ("7f6c6a51-bcf8-42ba-9220-52d62157d7db", "Azure Kubernetes Service RBAC Reader", "클러스터 안쪽을 읽지 못합니다.", "FDAI cannot read inside the cluster."),
    ("21090545-7ca7-4776-b22c-e363652d74d2", "Key Vault Reader", "비밀과 인증서의 만료일을 읽지 못합니다.", "FDAI cannot read when secrets and certificates expire."),
    ("b0d8363b-8ddd-447d-831f-62ca05bff136", "Monitoring Data Reader", "Prometheus 메트릭을 읽지 못합니다.", "FDAI cannot read Prometheus metrics."),
];

/// A role of one identity at one place. An inherited role counts for each subscription that it reaches.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(crate = "fdai_http_runtime::serde")]
struct Right {
    principal: String,
    role: String,
    /// The place in Azure in lower case, and its name for people.
    scope: String,
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(crate = "fdai_http_runtime::serde")]
struct Lost {
    principal: String,
    /// The name of the role, as the Console gives it.
    role: String,
    scope: String,
    at_ms: i64,
    /// The message that told it.
    told: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
struct Kept {
    /// By the ID of the assignment in lower case.
    rights: BTreeMap<String, Right>,
    lost: Vec<Lost>,
}

/// What one full read says about roles.
pub(super) struct Read<'a> {
    pub(super) rows: &'a [Value],
    /// The subscriptions that returned anything, as scopes of the inventory.
    pub(super) read_scopes: &'a BTreeSet<String>,
    /// Those of them whose roles were read as a whole.
    pub(super) judged: &'a BTreeSet<String>,
    /// `None` when FDAI looks at every subscription that it can read.
    pub(super) chosen: Option<&'a [String]>,
}

fn role_of(id: &str) -> Option<(&'static str, &'static str, &'static str)> {
    ROLES.iter().find(|(known, ..)| *known == id).map(|(_, name, ko, en)| (*name, *ko, *en))
}

fn lower<'a>(row: &'a Value, pointer: &str) -> std::borrow::Cow<'a, str> {
    let text = row.pointer(pointer).and_then(Value::as_str).unwrap_or("").trim();
    if text.bytes().any(|b| b.is_ascii_uppercase()) { text.to_ascii_lowercase().into() } else { text.into() }
}

fn subscription_of(scope: &str) -> Option<&str> {
    scope.strip_prefix("/subscriptions/")?.split('/').next().filter(|id| !id.is_empty())
}

fn inventory_scope(scope: &str) -> Option<String> {
    subscription_of(scope).map(scope_prefix_for_subscription)
}

/// The resource group or resource that `scope` is, or is inside of. `None` for a subscription.
fn holder(scope: &str) -> Option<String> {
    let parts: Vec<&str> = scope.split('/').collect();
    match parts.len() {
        0..=3 => None,
        4..=8 => Some(parts[..parts.len().min(5)].join("/")),
        _ => Some(parts[..9].join("/")),
    }
}

/// The roles that the identities of FDAI have.
fn rights_in(rows: &[Value], own: &BTreeMap<String, String>) -> BTreeMap<String, Right> {
    let names: HashMap<String, &str> = rows
        .iter()
        .filter(|row| lower(row, "/type") == "microsoft.resources/subscriptions")
        .filter_map(|row| Some((lower(row, "/id").into_owned(), row["name"].as_str()?)))
        .collect();
    rows.iter()
        .filter(|row| lower(row, "/type") == "microsoft.authorization/roleassignments")
        .filter_map(|row| {
            let principal = lower(row, "/properties/principalId").into_owned();
            let role = lower(row, "/properties/roleDefinitionId").rsplit('/').next().unwrap_or("").to_string();
            if !own.contains_key(&principal) || role_of(&role).is_none() {
                return None;
            }
            let id = lower(row, "/id").into_owned();
            let given = lower(row, "/properties/scope").trim_end_matches('/').to_string();
            let scope = if given.starts_with("/subscriptions/") { given } else { format!("/subscriptions/{}", subscription_of(&id)?) };
            let name = names.get(&scope).copied().unwrap_or_else(|| scope.rsplit('/').next().unwrap_or("")).to_string();
            Some((id, Right { principal, role, scope, name }))
        })
        .collect()
}

fn covers(right: &Right, principal: &str, role: &str, scope: &str) -> bool {
    right.principal == principal && right.role == role && scope.strip_prefix(right.scope.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What a read no longer shows, and what stays known without being read. What is not in either of them went
/// away with its resource or belongs to an identity that FDAI no longer has.
fn compare(before: &Kept, now: &BTreeMap<String, Right>, read: &Read<'_>, own: &BTreeMap<String, String>) -> (Vec<(String, Right)>, BTreeMap<String, Right>) {
    let ids: BTreeSet<String> = read.rows.iter().map(|row| lower(row, "/id").into_owned()).collect();
    let (mut missing, mut unread) = (Vec::new(), BTreeMap::new());
    for (id, right) in before.rights.iter().filter(|(id, right)| !now.contains_key(*id) && own.contains_key(&right.principal)) {
        if !inventory_scope(&right.scope).is_some_and(|scope| read.judged.contains(&scope)) {
            unread.insert(id.clone(), right.clone());
        } else if holder(&right.scope).is_none_or(|holder| ids.contains(&holder)) && !now.values().any(|one| covers(one, &right.principal, &right.role, &right.scope)) {
            missing.push((id.clone(), right.clone()));
        }
    }
    (missing, unread)
}

/// The subscriptions that FDAI should still see and that returned nothing, with the name from before.
fn silent(before: &Kept, read: &Read<'_>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for right in before.rights.values() {
        let (Some(id), Some(scope)) = (subscription_of(&right.scope), inventory_scope(&right.scope)) else { continue };
        let is_wanted = read.chosen.is_none_or(|chosen| chosen.iter().any(|one| one.trim().eq_ignore_ascii_case(id)));
        if is_wanted && !read.read_scopes.contains(&scope) {
            let name = out.entry(id.to_string()).or_insert_with(|| id.to_string());
            if holder(&right.scope).is_none() {
                name.clone_from(&right.name);
            }
        }
    }
    out
}

/// One message for one identity and one role, however many places lost it.
fn messages(lost: &[Right], own: &BTreeMap<String, String>, at_ms: i64) -> (Vec<AdminAlertSignal>, Vec<Lost>) {
    let mut groups: BTreeMap<(&str, &str), Vec<&Right>> = BTreeMap::new();
    for right in lost {
        groups.entry((&right.principal, &right.role)).or_default().push(right);
    }
    let (mut told, mut kept) = (Vec::new(), Vec::new());
    for ((principal, role), places) in groups {
        let Some((role, effect_ko, effect_en)) = role_of(role) else { continue };
        let part = own.get(principal).map_or("FDAI", String::as_str);
        let first = &places[0].name;
        let (place_ko, place_en) = match places.len() - 1 {
            0 => (first.clone(), first.clone()),
            more => (format!("{first} 외 {more}곳"), format!("{first} and {more} more")),
        };
        let all: Vec<&str> = places.iter().map(|place| place.scope.as_str()).collect();
        let key = format!("own-right:{principal}:{}", &sha256_hex(format!("{role}|{}|{at_ms}", all.join("|")).as_bytes())[..16]);
        kept.extend(places.iter().map(|place| Lost {
            principal: principal.to_string(), role: role.to_string(), scope: place.scope.clone(), at_ms, told: key.clone(),
        }));
        told.push(AdminAlertSignal {
            dedup_key: key,
            source: String::from("azure_inventory_observer"),
            severity: String::from("high"),
            scope: subscription_of(&places[0].scope).unwrap_or("").to_string(),
            title: format!("FDAI lost a role in Azure: {role}"),
            body: format!("The {part} identity of FDAI no longer has {role} on {place_en}. {effect_en} | To do: If nobody took it back on purpose, give it again in the list of missing permissions."),
            korean: Some((
                format!("FDAI의 Azure 권한이 사라짐: {role}"),
                format!("FDAI의 {part} 관리 ID가 {place_ko}에서 {role} 역할을 잃었습니다. {effect_ko} | 할 일: 일부러 회수한 것이 아니면 부족한 권한 목록에서 다시 주세요."),
            )),
            recommended_action: String::from(ACTION),
            // The screens show the subscription from the scope.
            target: holder(&places[0].scope).map(|_| places[0].scope.clone()).unwrap_or_default(),
            requires_hil_approval: false,
        });
    }
    (told, kept)
}

/// Ends a message once all of its places have the role again, and forgets what is a week old.
fn given_back(lost: &mut Vec<Lost>, now: &BTreeMap<String, Right>, at_ms: i64) -> Vec<AdminAlertSignal> {
    let has = |one: &Lost| {
        let id = ROLES.iter().find(|(_, name, ..)| *name == one.role).map_or("", |(id, ..)| *id);
        now.values().any(|right| covers(right, &one.principal, id, &one.scope))
    };
    let told: BTreeSet<String> = lost.iter().map(|one| one.told.clone()).collect();
    let roles: HashMap<String, (String, String)> = lost.iter().map(|one| (one.told.clone(), (one.role.clone(), subscription_of(&one.scope).unwrap_or("").to_string()))).collect();
    lost.retain(|one| !has(one));
    let ended = told.into_iter().filter(|key| !lost.iter().any(|one| one.told == *key)).filter_map(|key| {
        let (role, scope) = roles.get(&key)?;
        Some(AdminAlertSignal {
            dedup_key: format!("{key}:resolved"),
            source: String::from("azure_inventory_observer"),
            severity: String::from("resolved"),
            scope: scope.clone(),
            title: format!("[FDAI RESOLVED] FDAI has its role in Azure again: {role}"),
            body: String::from("FDAI reads there again with the next check."),
            korean: Some((format!("FDAI의 Azure 권한이 돌아옴: {role}"), String::from("다음 확인부터 다시 읽습니다."))),
            target: String::new(),
            recommended_action: String::from("verify_recovery_and_archive"),
            requires_hil_approval: false,
        })
    });
    let ended = ended.collect();
    lost.retain(|one| at_ms - one.at_ms < LOST_KEPT_MS);
    lost.sort_by_key(|one| std::cmp::Reverse(one.at_ms));
    lost.truncate(MOST_LOST);
    ended
}

/// The identities of FDAI with the part that uses them: those that the installer named, the one that this
/// process reads with, and its reader group. The sign-in of a person on a developer's computer is none.
fn own_identities(token: &str, rows: &[Value]) -> BTreeMap<String, String> {
    let mut own = crate::azure_log_observer::install_roles::own_accounts();
    let (id, is_person) = crate::denied_reads::account_of(token);
    if !is_person && !id.is_empty() {
        own.entry(id.to_ascii_lowercase()).or_insert_with(|| String::from("Core"));
    }
    let env = |name: &str| std::env::var(name).unwrap_or_default().trim().to_ascii_lowercase();
    let group = format!("/subscriptions/{}/resourcegroups/{}", env("AZURE_SUBSCRIPTION_ID"), env("AZURE_RESOURCE_GROUP"));
    for row in rows.iter().filter(|row| lower(row, "/id") == group) {
        let readers = lower(row, "/tags/fdai_reader_group");
        if !readers.is_empty() {
            own.entry(readers.into_owned()).or_insert_with(|| String::from("Core"));
        }
    }
    own
}

/// Judges one full read, and tells which roles the identities of FDAI lost or have again. `ask` reads one
/// address of Azure. People are told before it is stored, so a stop in between repeats a message and loses none.
async fn judge<F, R>(client: &mut PgWireClient, read: &Read<'_>, own: &BTreeMap<String, String>, at_ms: i64, ask: F) -> Result<Vec<AdminAlertSignal>, String>
where
    F: Fn(String) -> R,
    R: std::future::Future<Output = Result<Value, String>>,
{
    let stored = client.simple_query(&format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(KEY))).await?;
    let stored = stored.rows.first().and_then(|row| row.first()?.as_deref());
    let before: Kept = match stored {
        Some(text) => serde_json::from_str(text).map_err(|err| format!("{KEY} is not readable: {err}"))?,
        None => Kept::default(),
    };
    let now = rights_in(read.rows, own);
    let (missing, mut unread) = compare(&before, &now, read, own);
    let mut lost = Vec::new();
    for (at, (id, right)) in missing.into_iter().enumerate() {
        // The list of inherited roles comes from Azure itself and not from Resource Graph.
        let is_sure = super::inherited_roles::scope_of_inherited(&to_neutral_id(&id)).is_some();
        let is_gone = is_sure || (at < MOST_CHECKS && ask(format!("{id}?api-version=2022-04-01")).await.is_err_and(|err| err.contains("ARM HTTP 404")));
        if is_gone {
            lost.push(right);
        } else {
            unread.insert(id, right);
        }
    }
    let core = own.iter().find(|(_, part)| part.as_str() == "Core").map(|(id, _)| id.clone());
    for (id, name) in silent(&before, read).into_iter().take(MOST_CHECKS) {
        let scope = format!("/subscriptions/{id}");
        let Err(err) = ask(format!("{scope}?api-version=2022-12-01")).await else { continue };
        let is_below = |right: &Right| subscription_of(&right.scope) == Some(id.as_str());
        if err.contains("ARM HTTP 404") {
            unread.retain(|_, right| !is_below(right));
        } else if let (true, Some(core)) = (err.contains("ARM HTTP 403"), &core) {
            // The other roles there are compared again once the subscription can be read.
            unread.retain(|_, right| !(right.role == READER && right.scope == scope));
            if !before.lost.iter().any(|one| one.role == "Reader" && one.scope == scope) {
                // Core can read through its reader group as well.
                let held = before.rights.values().find(|right| right.role == READER && scope.starts_with(right.scope.as_str()));
                let principal = held.map_or(core, |right| &right.principal).clone();
                lost.push(Right { principal, role: READER.to_string(), scope, name });
            }
        }
    }
    let mut after = Kept { rights: now, lost: before.lost.clone() };
    let mut told = given_back(&mut after.lost, &after.rights, at_ms);
    let (messages, kept) = messages(&lost, own, at_ms);
    told.extend(messages);
    after.lost.extend(kept);
    after.rights.append(&mut unread);
    if !told.is_empty() {
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&told);
    }
    if after != before || stored.is_none() {
        client
            .simple_query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
                pg_quote_literal(KEY),
                pg_quote_literal(&json!(after).to_string())
            ))
            .await?;
    }
    Ok(told)
}

pub(super) async fn tell_lost_rights(pg_cfg: &PgConnectionConfig, arm_base: &str, token: &str, read: &Read<'_>) -> Result<usize, String> {
    let own = own_identities(token, read.rows);
    if own.is_empty() {
        return Ok(0);
    }
    let ask = |path: String| async move { send_arm_json(Method::GET, &format!("{arm_base}{path}"), token, None).await };
    let mut client = PgWireClient::checkout_pooled(pg_cfg).await?;
    let told = judge(&mut client, read, &own, now_unix_secs_i64() * 1_000, ask).await;
    PgWireClient::checkin_pooled(pg_cfg, client).await;
    told.map(|told| told.len())
}

#[cfg(test)]
#[path = "lost_rights_tests.rs"]
mod tests;
