// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the account behind an alert may do in Azure, read from the ontology.
//!
//! The inventory observer keeps every role assignment with its holder, role, and scope. That tells
//! how urgent an account alert is and is added to its text. It only ever adds: an account without
//! known roles (a group membership, for example, is not visible here), or an ontology that cannot be
//! read, leaves the alert as it is and never holds it back.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryControlFinding;
use fdai_http_runtime::serde_json::Value;

use fdai_http_runtime::pg_adapter::PgWireClient;
use super::MandatoryPriority;

const MAX_ACCOUNTS: usize = 200;
const MAX_ASSIGNMENTS: usize = 2_000;
/// Roles named in one alert, widest first.
const NAMED: usize = 3;

/// `sign-in name -> Entra object ID` of the accounts seen lately. Never saved.
#[derive(Default)]
pub(super) struct AccountIds(BTreeMap<String, String>);

impl AccountIds {
    const MAX: usize = 20_000;

    pub(super) fn learn(&mut self, name: &str, id: &str) {
        let (name, id) = (name.trim().to_ascii_lowercase(), id.trim().to_ascii_lowercase());
        if !name.is_empty() && is_object_id(&id) && (self.0.len() < Self::MAX || self.0.contains_key(&name)) {
            self.0.insert(name, id);
        }
    }

    fn resolve(&self, account: &str) -> Option<String> {
        let account = account.trim().to_ascii_lowercase();
        if is_object_id(&account) {
            return Some(account);
        }
        self.0.get(&account).cloned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HeldRole {
    pub role: String,
    pub scope: String,
    /// May change everything, or give rights to others.
    pub powerful: bool,
}

impl HeldRole {
    /// The whole subscription, a management group, or the tenant.
    fn is_wide(&self) -> bool {
        let scope = self.scope.trim_matches('/').to_ascii_lowercase();
        scope.is_empty() || scope.contains("managementgroups") || (scope.starts_with("subscriptions/") && scope.split('/').count() == 2)
    }
}

fn is_object_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
}

/// Only the account controls: elsewhere the catalog already says how urgent an act is.
fn is_account_control(control: &str) -> bool {
    ["ex-01", "ex-02", "ex-07", "ex-08", "ex-13", "ex-14", "ex-15"].iter().any(|c| control.ends_with(c))
}

fn accounts_of(f: &MandatoryControlFinding, ids: &AccountIds) -> Vec<String> {
    if !is_account_control(&f.control_id) {
        return Vec::new();
    }
    [f.actor.as_str(), f.target_resource.as_str()].iter().filter_map(|a| ids.resolve(a)).collect()
}

fn build_sql(accounts: &BTreeSet<String>) -> String {
    let list: Vec<String> = accounts.iter().filter(|a| is_object_id(a)).take(MAX_ACCOUNTS).map(|a| format!("'{a}'")).collect();
    format!(
        "SELECT lower(properties #>> '{{properties,properties,principalId}}'), \
                coalesce(properties #>> '{{properties,properties,fdaiObservedSettings,role_name}}', ''), \
                coalesce(properties #>> '{{properties,properties,scope}}', ''), \
                coalesce((properties #> '{{properties,properties,fdaiObservedSettings,role_actions}}')::text, '[]') \
         FROM ontology_resource \
         WHERE properties @> '{{\"type\":\"authorization.role-assignment\"}}' \
           AND lower(properties #>> '{{properties,properties,principalId}}') IN ({}) \
         ORDER BY length(coalesce(properties #>> '{{properties,properties,scope}}', '')), id LIMIT {MAX_ASSIGNMENTS};",
        list.join(", ")
    )
}

fn is_powerful(actions: &str) -> bool {
    let actions: Vec<Value> = fdai_http_runtime::serde_json::from_str(actions).unwrap_or_default();
    actions.iter().filter_map(Value::as_str).any(|a| {
        let a = a.to_ascii_lowercase();
        a == "*" || a == "microsoft.authorization/*" || a.starts_with("microsoft.authorization/roleassignments/") && !a.ends_with("/read")
    })
}

/// Roles of the accounts behind `findings`. Empty when none is known or the ontology does not answer.
pub(super) async fn load(
    client: &mut PgWireClient,
    findings: &[MandatoryControlFinding],
    ids: &AccountIds,
) -> BTreeMap<String, Vec<HeldRole>> {
    let accounts: BTreeSet<String> = findings.iter().flat_map(|f| accounts_of(f, ids)).collect();
    let mut out: BTreeMap<String, Vec<HeldRole>> = BTreeMap::new();
    if accounts.is_empty() {
        return out;
    }
    let Ok(answer) = client.simple_query(&build_sql(&accounts)).await else {
        return out;
    };
    for row in answer.rows {
        let cell = |i: usize| row.get(i).and_then(|v| v.as_deref()).unwrap_or("").to_string();
        out.entry(cell(0)).or_default().push(HeldRole { role: cell(1), scope: cell(2), powerful: is_powerful(&cell(3)) });
    }
    out
}

/// The finding as it is alerted: with the known roles, and more urgent when they reach far.
pub(super) fn explain(
    f: &MandatoryControlFinding,
    roles: &BTreeMap<String, Vec<HeldRole>>,
    ids: &AccountIds,
) -> MandatoryControlFinding {
    let mut out = f.clone();
    let mut named = BTreeSet::new();
    for account in accounts_of(f, ids) {
        let Some(held) = roles.get(&account).filter(|_| named.insert(account.clone())) else { continue };
        let mut held: Vec<&HeldRole> = held.iter().collect();
        held.sort_by_key(|r| (!r.powerful, !r.is_wide()));
        let text: Vec<String> = held
            .iter()
            .take(NAMED)
            .map(|r| format!("{} @ {}", if r.role.is_empty() { "?" } else { &r.role }, if r.scope.is_empty() { "/" } else { &r.scope }))
            .collect();
        let more = held.len().saturating_sub(NAMED);
        let more = if more > 0 { format!(" (+{more})") } else { String::new() };
        out.evidence.push(format!("azure_roles={}{more}", text.join(", ")));
        if held.iter().any(|r| r.powerful && r.is_wide()) {
            out.priority = MandatoryPriority::High;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;
    use fdai_contracts::subscription_security::AttackPathSeverity;
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{MandatoryEvaluationStatus, MandatoryNotificationChannel};

    const SP: &str = "11111111-1111-4111-8111-111111111111";

    fn finding(control: &str, actor: &str) -> MandatoryControlFinding {
        MandatoryControlFinding {
            control_id: format!("fdai.mon.{control}"),
            priority: MandatoryPriority::Medium,
            severity: AttackPathSeverity::High,
            channel: MandatoryNotificationChannel::TeamsOnly,
            direct_azure_alert_sms: false,
            status: MandatoryEvaluationStatus::Violated,
            actor: String::from(actor),
            source_ip: String::from("203.0.113.5"),
            target_resource: String::from("Azure Resource Manager"),
            subscription_id: String::new(),
            event_time_ms: 0,
            title_en: String::new(),
            title_ko: String::new(),
            evidence: vec![String::from("ip=203.0.113.5")],
            governance_proposal_hint: None,
        }
    }

    fn role(role: &str, scope: &str, powerful: bool) -> HeldRole {
        HeldRole { role: String::from(role), scope: String::from(scope), powerful }
    }

    #[test]
    fn roles_explain_and_raise_but_never_remove() {
        let mut ids = AccountIds::default();
        ids.learn("Kim@example.invalid", SP);
        let mut roles = BTreeMap::from([(String::from(SP), vec![role("Reader", "/subscriptions/s", false), role("Contributor", "/subscriptions/s/resourceGroups/a", true)])]);
        for actor in [SP, "kim@example.invalid"] {
            let narrow = explain(&finding("ex-08", actor), &roles, &ids);
            assert_eq!(narrow.priority, MandatoryPriority::Medium);
            assert_eq!(narrow.evidence[1], "azure_roles=Contributor @ /subscriptions/s/resourceGroups/a, Reader @ /subscriptions/s");
        }
        roles.insert(String::from(SP), vec![role("Owner", "/subscriptions/s", true)]);
        assert_eq!(explain(&finding("ex-08", SP), &roles, &ids).priority, MandatoryPriority::High);
        let unknown = finding("ex-08", "someone@example.invalid");
        assert_eq!(explain(&unknown, &roles, &ids), unknown, "nothing known changes nothing");
        let other = finding("al-06", SP);
        assert_eq!(explain(&other, &roles, &ids), other);
    }

    #[test]
    fn only_object_ids_reach_the_query() {
        let sql = build_sql(&BTreeSet::from([String::from(SP), String::from("x' OR '1'='1")]));
        assert!(sql.contains(SP) && !sql.contains("OR '1'"));
        assert!(is_powerful(&json!(["Microsoft.Authorization/roleAssignments/write"]).to_string()) && is_powerful("[\"*\"]"));
        assert!(!is_powerful("[\"*/read\",\"Microsoft.Authorization/roleAssignments/read\"]"));
    }

    /// `FDAI_ONTOLOGY_READ_URL` names a database with an inventory; it is only read.
    #[tokio::test]
    #[ignore = "needs a database with an inventory"]
    async fn reads_real_assignments() {
        let Ok(url) = std::env::var("FDAI_ONTOLOGY_READ_URL") else {
            return println!("skipped: FDAI_ONTOLOGY_READ_URL is not set");
        };
        let cfg = fdai_http_runtime::pg_adapter::PgConnectionConfig::from_dsn(&url).expect("url");
        let mut client = PgWireClient::checkout_pooled(&cfg).await.expect("connect");
        let id = std::env::var("FDAI_ONTOLOGY_ACCOUNT").expect("FDAI_ONTOLOGY_ACCOUNT");
        let roles = load(&mut client, &[finding("ex-08", &id)], &AccountIds::default()).await;
        let held = roles.get(&id).expect("roles");
        println!("assignments {} powerful {} wide {}", held.len(), held.iter().filter(|r| r.powerful).count(), held.iter().filter(|r| r.is_wide()).count());
        assert!(held.iter().all(|r| !r.role.is_empty()));
    }
}
