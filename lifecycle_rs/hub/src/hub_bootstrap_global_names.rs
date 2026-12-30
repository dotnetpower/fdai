// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-only check of the planned names that must be unique in all of Azure.
//!
//! Azure refuses a name that somebody else uses only in the middle of an installation. The wizard asks
//! before the plan. The installer uses a name again when it belongs to this installation, so a name in
//! use is not always an error.

use super::*;
use crate::hub_azure_update::run_az_stdout;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// Azure answers in about one second, but for some storage account names always after 31 seconds.
const AZ_TIMEOUT_SECS: u64 = 45;
/// How long the setup check waits for an answer. A later answer is kept for the next check.
const PREFLIGHT_WAIT: Duration = Duration::from_secs(5);
const ANSWER_LIFETIME: Duration = Duration::from_secs(600);

/// Key, resource type, and path of Azure's own name check. The Azure OpenAI account is not here,
/// because the installer adds a hash to its DNS name.
const CHECKS: [(&str, &str, &str); 4] = [
    ("acr", "Microsoft.ContainerRegistry/registries", "Microsoft.ContainerRegistry/checkNameAvailability?api-version=2023-07-01"),
    ("storage_account", "Microsoft.Storage/storageAccounts", "Microsoft.Storage/checkNameAvailability?api-version=2023-01-01"),
    ("key_vault", "Microsoft.KeyVault/vaults", "Microsoft.KeyVault/checkNameAvailability?api-version=2022-07-01"),
    ("postgres", "Microsoft.DBforPostgreSQL/flexibleServers", "Microsoft.DBforPostgreSQL/checkNameAvailability?api-version=2022-12-01"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    subscription: String,
    resource_group: String,
    region: String,
    /// Key and name, in the order of `CHECKS`.
    names: Vec<(&'static str, String)>,
}

impl Target {
    fn answer_key(&self, key: &str, name: &str) -> String {
        format!("{}|{}|{}|{key}|{name}", self.subscription, self.resource_group, self.region).to_ascii_lowercase()
    }
}

/// Answers of Azure, shared by the wizard and the setup check, and the questions that still run.
#[derive(Clone, Debug, Default)]
pub(super) struct GlobalNames {
    answers: BTreeMap<String, (Instant, Value)>,
    asking: BTreeSet<String>,
}

impl GlobalNames {
    fn answer(&self, id: &str) -> Option<&Value> {
        self.answers.get(id).filter(|(at, _)| at.elapsed() < ANSWER_LIFETIME).map(|(_, row)| row)
    }

    /// One row for each name, or nothing when no name of the target was asked.
    fn rows(&self, target: &Target) -> Vec<Value> {
        let ids: Vec<String> = target.names.iter().map(|(key, name)| target.answer_key(key, name)).collect();
        if !ids.iter().any(|id| self.asking.contains(id) || self.answer(id).is_some()) {
            return Vec::new();
        }
        let row = |((key, name), id): (&(&'static str, String), &String)| {
            self.answer(id).cloned().unwrap_or_else(|| row_json(key, name, describe(key, target, &Answer::Unknown, None, None)))
        };
        target.names.iter().zip(&ids).map(row).collect()
    }
}

fn row_json(key: &str, name: &str, (state, detail, detail_ko): (&str, String, String)) -> Value {
    json!({"key": key, "name": name, "state": state, "detail": detail, "detail_ko": detail_ko})
}

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Available,
    /// The name is in use. It can still be a resource of this installation.
    InUse,
    /// Azure does not allow the name itself, for example a reserved word.
    Refused(String),
    Unknown,
}

fn classify_answer(raw: Result<String, String>) -> Answer {
    let Some(answer) = raw.ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()) else {
        return Answer::Unknown;
    };
    match answer.get("nameAvailable").and_then(Value::as_bool) {
        Some(true) => Answer::Available,
        Some(false) if answer.get("reason").and_then(Value::as_str) == Some("AlreadyExists") => Answer::InUse,
        Some(false) => {
            let message = answer.get("message").and_then(Value::as_str).unwrap_or("").trim();
            Answer::Refused(message.chars().take(300).collect())
        }
        None => Answer::Unknown,
    }
}

fn group_of(id: &str) -> Option<&str> {
    let mut parts = id.split('/');
    parts.find(|p| p.eq_ignore_ascii_case("resourceGroups"))?;
    parts.next().filter(|g| !g.is_empty())
}

/// A deleted Key Vault keeps its name until Azure removes it for good.
#[derive(Debug, Default)]
struct DeletedVault {
    group: String,
    region: String,
    until: String,
}

/// State and English and Korean text of one name. Only `taken` and `refused` stop a plan.
fn describe(key: &str, target: &Target, answer: &Answer, own_id: Option<&str>, deleted: Option<&DeletedVault>) -> (&'static str, String, String) {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    match answer {
        Answer::Available => ("available", "This name is free in Azure.".into(), "Azure에서 쓸 수 있는 이름입니다.".into()),
        Answer::Unknown => (
            "unknown",
            "Azure did not answer whether this name is free.".into(),
            "이 이름을 쓸 수 있는지 Azure에서 확인하지 못했습니다.".into(),
        ),
        Answer::Refused(message) => (
            "refused",
            format!("Azure does not allow this name. {message}").trim().into(),
            format!("Azure에서 허용하지 않는 이름입니다. {message}").trim().into(),
        ),
        Answer::InUse => match (own_id.and_then(group_of), deleted) {
            (Some(group), _) if same(group, &target.resource_group) => (
                "reused",
                "It already exists in this resource group. The installation uses it.".into(),
                "이 리소스 그룹에 이미 있습니다. 설치할 때 그대로 씁니다.".into(),
            ),
            // The installer takes a registry of the subscription from any resource group.
            (Some(group), _) if key == "acr" => (
                "shared",
                format!("The registry already exists in resource group {group}. The installation shares it. Change the name to create a separate one."),
                format!("리소스 그룹 {group}에 이미 있는 레지스트리입니다. 설치할 때 함께 씁니다. 따로 만들려면 이름을 바꾸세요."),
            ),
            (Some(group), _) => (
                "taken",
                format!("Resource group {group} of this subscription already uses this name. Change the name."),
                format!("이 구독의 리소스 그룹 {group}에서 이미 쓰는 이름입니다. 이름을 바꾸세요."),
            ),
            (None, Some(v)) if same(&v.group, &target.resource_group) && same(&v.region, &target.region) => (
                "reused",
                "A deleted Key Vault of this resource group has this name. The installation recovers it.".into(),
                "이 리소스 그룹에서 삭제된 Key Vault의 이름입니다. 설치할 때 복구해서 씁니다.".into(),
            ),
            (None, Some(v)) => (
                "taken",
                format!("A deleted Key Vault of resource group {} keeps this name until {}. Change the name, or purge that vault.", v.group, v.until),
                format!("리소스 그룹 {}에서 삭제된 Key Vault가 {}까지 이 이름을 갖고 있습니다. 이름을 바꾸거나 그 Key Vault를 영구 삭제하세요.", v.group, v.until),
            ),
            (None, None) => (
                "taken",
                "Another Azure customer or a subscription that you cannot see already uses this name. Change the name.".into(),
                "다른 Azure 사용자나 볼 수 없는 구독에서 이미 쓰는 이름입니다. 이름을 바꾸세요.".into(),
            ),
        },
    }
}

fn is_blocking(row: &Value) -> bool {
    matches!(row.get("state").and_then(Value::as_str), Some("taken" | "refused"))
}

async fn find_own(target: &Target, resource_type: &str, name: &str) -> Option<String> {
    let args = [
        "resource", "list", "--subscription", &target.subscription, "--name", name, "--resource-type", resource_type,
        "--query", "[0].id", "-o", "tsv", "--only-show-errors",
    ];
    run_az_stdout(&args, AZ_TIMEOUT_SECS).await.ok().map(|id| id.trim().to_string()).filter(|id| !id.is_empty())
}

async fn find_deleted_vault(target: &Target, name: &str) -> Option<DeletedVault> {
    let query = format!("[?name=='{name}'] | [0].properties");
    let args = [
        "keyvault", "list-deleted", "--subscription", &target.subscription, "--resource-type", "vault",
        "--query", &query, "-o", "json", "--only-show-errors",
    ];
    let found: Value = serde_json::from_str(&run_az_stdout(&args, AZ_TIMEOUT_SECS).await.ok()?).ok()?;
    let field = |key: &str| found.get(key).and_then(Value::as_str).unwrap_or("");
    Some(DeletedVault {
        group: group_of(field("vaultId"))?.to_string(),
        region: field("location").to_string(),
        until: field("scheduledPurgeDate").chars().take(10).collect(),
    })
}

async fn check_one(target: &Target, key: &str, name: &str) -> Value {
    let Some((_, resource_type, path)) = CHECKS.iter().find(|(k, ..)| *k == key) else {
        return Value::Null;
    };
    let url = format!("/subscriptions/{}/providers/{path}", target.subscription);
    let body = json!({"name": name, "type": resource_type}).to_string();
    let args = [
        "rest", "--method", "post", "--url", &url, "--headers", "Content-Type=application/json", "--body", &body,
        "-o", "json", "--only-show-errors",
    ];
    let answer = classify_answer(run_az_stdout(&args, AZ_TIMEOUT_SECS).await);
    let (mut own, mut deleted) = (None, None);
    if answer == Answer::InUse {
        own = find_own(target, resource_type, name).await;
        if own.is_none() && key == "key_vault" {
            deleted = find_deleted_vault(target, name).await;
        }
    }
    row_json(key, name, describe(key, target, &answer, own.as_deref(), deleted.as_ref()))
}

/// Asks Azure for the names without an answer, each in its own task, and waits for the rows. The tasks
/// go on after `wait`, so a slow answer still arrives for the next request.
async fn ask(ctx: &Arc<BootstrapContext>, target: &Target, wait: Duration, renew: bool) -> Vec<Value> {
    let ids: Vec<String> = target.names.iter().map(|(key, name)| target.answer_key(key, name)).collect();
    {
        let Ok(mut guard) = ctx.session.write() else { return Vec::new() };
        let known = &mut guard.global_names;
        known.answers.retain(|id, (at, row)| {
            let unknown = row.get("state").and_then(Value::as_str) == Some("unknown");
            at.elapsed() < ANSWER_LIFETIME && !((renew || unknown) && ids.contains(id))
        });
        for ((key, name), id) in target.names.iter().zip(&ids) {
            if known.answers.contains_key(id) || !known.asking.insert(id.clone()) {
                continue;
            }
            let (ctx, target, key, name, id) = (Arc::clone(ctx), target.clone(), *key, name.clone(), id.clone());
            tokio::spawn(async move {
                let row = check_one(&target, key, &name).await;
                if let Ok(mut guard) = ctx.session.write() {
                    guard.global_names.asking.remove(&id);
                    guard.global_names.answers.insert(id, (Instant::now(), row));
                }
            });
        }
    }
    let started = Instant::now();
    loop {
        {
            let Ok(guard) = ctx.session.read() else { return Vec::new() };
            if started.elapsed() >= wait || !ids.iter().any(|id| guard.global_names.asking.contains(id)) {
                return guard.global_names.rows(target);
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn can_ask_azure() -> bool {
    !cfg!(test) && std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() != Some("1")
}

/// Only valid names are asked, so a name can never change the request.
fn checked_names<'a>(names: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<(&'static str, String)> {
    let given: BTreeMap<&str, &str> = names.collect();
    CHECKS
        .iter()
        .filter_map(|(key, ..)| {
            let name = crate::hub_bootstrap_naming::validate_arm_name_for_key(key, given.get(key)?).ok()?;
            Some((*key, name))
        })
        .collect()
}

fn session_target(s: &BootstrapSessionState) -> Option<Target> {
    if s.install_target == "lifecycle-hub" || s.accounts.is_empty() {
        return None;
    }
    let subscription = s.target_subscription().0?;
    let sel = BootstrapMatrixSelection {
        runtime_platform: s.runtime_platform.clone(),
        database_placement: s.database_placement.clone(),
        deployment_mode: s.deployment_mode.clone(),
        region: s.region.clone(),
    };
    let planned = resolve_planned_resources_with_network(
        &sel,
        Some(&subscription),
        s.resource_group.as_deref(),
        s.vnet_name.as_deref(),
        s.vnet_cidr.as_deref(),
        &s.network_access_mode,
        &s.naming,
    );
    let resource_group = planned.iter().find(|r| r.key == "resource_group")?.name.clone();
    let names = checked_names(planned.iter().map(|r| (r.key.as_str(), r.name.as_str())));
    Some(Target { subscription, resource_group, region: s.region.clone(), names })
}

/// Reads the names of the current plan for the preflight, outside the session lock.
pub(super) async fn refresh(ctx: &Arc<BootstrapContext>, force_refresh: bool) {
    let wanted = ctx.session.read().ok().and_then(|guard| session_target(&guard));
    if let Some(wanted) = wanted.filter(|_| can_ask_azure()) {
        ask(ctx, &wanted, PREFLIGHT_WAIT, force_refresh).await;
    }
}

/// Preflight row, and whether the names allow a plan. No row while nothing was asked.
pub(super) fn preflight_row(s: &BootstrapSessionState) -> (Option<Value>, bool) {
    let rows = session_target(s).map(|target| s.global_names.rows(&target)).unwrap_or_default();
    if rows.is_empty() {
        return (None, true);
    }
    let state = |row: &Value| row.get("state").and_then(Value::as_str).unwrap_or("").to_string();
    let blocked = rows.iter().any(is_blocking);
    let status = if blocked {
        "fail"
    } else if rows.iter().any(|r| state(r) == "unknown") {
        "unverified"
    } else {
        "pass"
    };
    let text = |field: &str| {
        let part = |r: &Value| {
            let get = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            format!("{}: {}", get("name"), get(field))
        };
        // A free name needs no words of its own while another one needs attention.
        let shown: Vec<&Value> = rows.iter().filter(|r| !blocked || is_blocking(r)).collect();
        shown.into_iter().map(part).collect::<Vec<_>>().join(" ")
    };
    let row = json!({
        "id": "global-names",
        "label": "Names that must be unique in Azure",
        "label_ko": "Azure 전역 고유 이름 중복 확인",
        "status": status,
        "reference": status == "unverified",
        "detail": text("detail"),
        "detail_ko": text("detail_ko"),
        "names": rows,
    });
    (Some(row), !blocked)
}

/// `POST /setup/api/naming/availability` with `{"resource_group", "region", "names": {"acr": "..."}}`.
/// `"renew": true` asks again for names with an answer. It reads Azure only and changes nothing.
pub(super) async fn handle_setup_api_naming_availability(
    State(ctx): State<Arc<BootstrapContext>>,
    req: Request,
) -> Response {
    let (headers, payload) = match read_setup_json(req).await {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let (expected_csrf, subscription) = {
        let Ok(g) = ctx.session.read() else {
            return json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
        };
        (g.csrf_token.clone(), g.target_subscription().0.filter(|_| !g.accounts.is_empty()))
    };
    if let Err(resp) = require_csrf(&headers, &expected_csrf, ctx.hub.remote_policy.is_remote_mode()) {
        return resp;
    }
    let group = payload.get("resource_group").and_then(Value::as_str).unwrap_or("");
    let region = payload.get("region").and_then(Value::as_str).unwrap_or("");
    let resource_group = match validate_azure_resource_group(group) {
        Ok(group) if !group.is_empty() && is_valid_azure_region(region) => group,
        _ => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_resource_group"})),
    };
    let given = payload.get("names").and_then(Value::as_object).cloned().unwrap_or_default();
    let names = checked_names(given.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?))));
    let rows = match subscription {
        Some(subscription) if can_ask_azure() => {
            let target = Target { subscription, resource_group, region: region.to_string(), names };
            let renew = payload.get("renew").and_then(Value::as_bool) == Some(true);
            ask(&ctx, &target, Duration::from_secs(AZ_TIMEOUT_SECS + 5), renew).await
        }
        _ => Vec::new(),
    };
    json_resp(StatusCode::OK, &json!({"names": rows}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target {
            subscription: "00000000-0000-0000-0000-00000000000a".into(),
            resource_group: "rg-fdai".into(),
            region: "koreacentral".into(),
            names: vec![("acr", "crfdai1".into()), ("key_vault", "kv-fdai-1".into())],
        }
    }
    fn id(group: &str) -> String {
        format!("/subscriptions/s/resourceGroups/{group}/providers/Microsoft.KeyVault/vaults/kv-fdai-1")
    }

    #[test]
    fn only_a_clear_answer_says_that_a_name_is_free_or_in_use() {
        let ask = |raw: &str| classify_answer(Ok(raw.into()));
        assert_eq!(ask(r#"{"nameAvailable":true}"#), Answer::Available);
        assert_eq!(ask(r#"{"nameAvailable":false,"reason":"AlreadyExists","message":"in use"}"#), Answer::InUse);
        assert_eq!(ask(r#"{"nameAvailable":false,"reason":"AccountNameInvalid","message":"Reserved."}"#), Answer::Refused("Reserved.".into()));
        assert_eq!(ask("{}"), Answer::Unknown);
        assert_eq!(classify_answer(Err("AuthorizationFailed".into())), Answer::Unknown);
    }

    #[test]
    fn a_name_in_use_stops_the_plan_only_when_the_installer_cannot_use_it() {
        let t = target();
        let state = |key: &str, own: Option<&str>, deleted: Option<&DeletedVault>| describe(key, &t, &Answer::InUse, own, deleted).0;
        assert_eq!(state("key_vault", Some(&id("RG-FDAI")), None), "reused");
        assert_eq!(state("key_vault", Some(&id("rg-other")), None), "taken");
        assert_eq!(state("acr", Some(&id("rg-other")), None), "shared");
        assert_eq!(state("acr", None, None), "taken");
        let deleted = |group: &str, region: &str| DeletedVault { group: group.into(), region: region.into(), until: "2027-01-04".into() };
        assert_eq!(state("key_vault", None, Some(&deleted("rg-fdai", "KoreaCentral"))), "reused");
        assert_eq!(state("key_vault", None, Some(&deleted("rg-fdai", "japaneast"))), "taken");
        let (_, en, ko) = describe("key_vault", &t, &Answer::InUse, None, Some(&deleted("rg-old", "koreacentral")));
        assert!(en.contains("rg-old") && en.contains("2027-01-04"), "{en}");
        assert!(ko.contains("rg-old") && ko.contains("2027-01-04"), "{ko}");
    }

    #[test]
    fn only_valid_names_of_the_checked_types_are_asked() {
        let given = [("acr", "Bad Name"), ("key_vault", "kv-fdai-1"), ("ai_account", "oai-fdai-1"), ("postgres", "x' || 'y")];
        assert_eq!(checked_names(given.into_iter()), vec![("key_vault", String::from("kv-fdai-1"))]);
    }

    #[test]
    fn every_name_with_the_global_mark_is_checked() {
        for (key, ..) in CHECKS {
            assert!(crate::hub_bootstrap_naming::is_global_unique_key(key), "{key}");
        }
        assert!(!crate::hub_bootstrap_naming::is_global_unique_key("ai_account"));
    }

    #[test]
    fn the_preflight_row_belongs_to_the_current_names() {
        let mut s = new_bootstrap_session(BootstrapDefaults::from_env());
        s.accounts = vec![json!({"id": "00000000-0000-0000-0000-00000000000a", "tenant_id": "t", "user": "ops@example.com"})];
        assert!(preflight_row(&s).0.is_none() && preflight_row(&s).1);
        let target = session_target(&s).unwrap();
        let fill = |s: &mut BootstrapSessionState, states: &[&str]| {
            s.global_names = GlobalNames::default();
            for ((key, name), state) in target.names.iter().zip(states) {
                let row = row_json(key, name, (state, "d".into(), "k".into()));
                s.global_names.answers.insert(target.answer_key(key, name), (Instant::now(), row));
            }
        };
        assert!(target.names.len() >= 2);
        fill(&mut s, &["taken", "available", "available"]);
        let (shown, ok) = preflight_row(&s);
        assert!(!ok);
        assert_eq!(shown.unwrap()["status"], "fail");
        fill(&mut s, &["reused", "available", "available"]);
        assert_eq!(preflight_row(&s).0.unwrap()["status"], "pass");
        // A name whose answer is still on its way does not stop the plan.
        fill(&mut s, &["reused"]);
        let (shown, ok) = preflight_row(&s);
        assert!(ok);
        assert_eq!(shown.unwrap()["status"], "unverified");
        // Another name has not been asked yet.
        fill(&mut s, &["taken", "taken", "taken"]);
        s.naming.org_code = String::from("acme");
        assert!(preflight_row(&s).0.is_none() && preflight_row(&s).1);
    }
}
