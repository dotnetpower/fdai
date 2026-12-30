// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Readable names for the accounts that alerts record. Azure records an app or a managed identity only
//! by its ID. The inventory names the identities it holds, and Microsoft Entra ID names the rest, also
//! an app that was deleted in the last 30 days. Names from Entra ID stay in memory only.

use super::*;
use crate::directory_search::{Asked, DELETED_APP};
use std::{collections::HashMap, future::Future, time::Duration};

/// The list of alerts does not wait longer for names.
const WAIT: Duration = Duration::from_secs(4);

fn is_guid(value: &str) -> bool {
    value.len() == 36 && value.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The names of managed identities by their principal and client ID.
async fn identity_names(db: &DbHandle) -> HashMap<String, String> {
    let sql = "SELECT lower(properties #>> '{properties,properties,principalId}'), \
                      lower(properties #>> '{properties,properties,clientId}'), properties->>'name' \
               FROM ontology_resource WHERE object_type = 'Resource' AND properties->>'type' = 'managed-identity' LIMIT 5000";
    let Ok(read) = db.query_single_readonly(sql).await else { return HashMap::new() };
    let mut names = HashMap::new();
    for row in &read.rows {
        let name = cell_str(row, 2);
        for id in [cell_str(row, 0), cell_str(row, 1)] {
            if !id.is_empty() && !name.is_empty() {
                names.insert(id, name.clone());
            }
        }
    }
    names
}

#[derive(Debug, Default)]
pub(super) struct Accounts {
    inventory: HashMap<String, String>,
    asked: Asked,
}

impl Accounts {
    /// Reads the names behind these accounts, given in lower case.
    pub(super) async fn read<F, R>(db: &DbHandle, accounts: impl Iterator<Item = &str>, ask: F) -> Self
    where
        F: FnOnce(Vec<(String, String)>) -> R,
        R: Future<Output = Asked>,
    {
        let ids: std::collections::BTreeSet<&str> = accounts.filter(|account| is_guid(account)).collect();
        if ids.is_empty() {
            return Self::default();
        }
        let inventory = identity_names(db).await;
        let unknown: Vec<(String, String)> = ids
            .iter()
            .filter(|id| !inventory.contains_key(**id))
            .flat_map(|id| ["ServicePrincipal", DELETED_APP, "User"].map(|kind| ((*id).to_string(), kind.to_string())))
            .collect();
        let asked = if unknown.is_empty() {
            Asked::default()
        } else {
            tokio::time::timeout(WAIT, ask(unknown)).await.unwrap_or(Asked { why: "unreachable", ..Asked::default() })
        };
        Self { inventory, asked }
    }

    /// Why some names are missing: `denied`, `signed_out`, `unreachable`, or nothing.
    pub(super) fn unread(&self) -> Value {
        json!({ "why": self.asked.why, "needs": self.asked.needs })
    }

    /// Who this is: `by` is `system`, `person`, or `service`. `account_id` is the start of an ID, because
    /// several apps can have one name. `account_gone` says that Entra ID does not hold the account now.
    pub(super) fn describe(&self, account: &str) -> Value {
        let found = self.asked.names.get(account);
        let short = |name: &str| name.split_once('@').map_or(name, |(person, _)| person).chars().filter(|c| !c.is_control()).take(80).collect::<String>();
        let id: String = if is_guid(account) { account.chars().take(8).collect() } else { String::new() };
        let is_person = account.contains('@') || found.is_some_and(|n| n.kind == "User");
        let name = if id.is_empty() {
            short(account)
        } else if let Some(name) = self.inventory.get(account) {
            name.clone()
        } else {
            found.map(|n| short(if n.sign_in.is_empty() { &n.name } else { &n.sign_in })).unwrap_or_default()
        };
        let is_named = !name.is_empty();
        json!({
            "by": if account.is_empty() { "system" } else if is_person { "person" } else { "service" },
            "account_key": account,
            "account": if is_named { &name } else { &id },
            "account_id": id,
            "account_named": is_named || account.is_empty(),
            "account_gone": found.is_some_and(|n| n.kind == DELETED_APP)
                || (!is_named && self.asked.why.is_empty() && self.asked.absent.contains(account)),
        })
    }

    /// The name for the text of a message.
    pub(super) fn label(&self, account: &str) -> String {
        let who = self.describe(account);
        let (name, id) = (who["account"].as_str().unwrap_or(""), who["account_id"].as_str().unwrap_or(""));
        match (who["account_named"] == true, id.is_empty()) {
            (true, true) => name.to_string(),
            (true, false) => format!("{name} ({id})"),
            (false, _) => format!("ID {id}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directory_search::Named;

    const APP: &str = "11111111-2222-3333-4444-555555555555";
    const OLD: &str = "22222222-2222-3333-4444-555555555555";
    const ANN: &str = "33333333-2222-3333-4444-555555555555";
    const NONE: &str = "44444444-2222-3333-4444-555555555555";

    fn asked(why: &'static str) -> Asked {
        let named = |name: &str, sign_in: &str, kind: &str| Named { name: name.into(), sign_in: sign_in.into(), kind: kind.into() };
        Asked {
            names: [
                (APP.to_string(), named("deploy-app", "", "Application")),
                (OLD.to_string(), named("old-app", "", DELETED_APP)),
                (ANN.to_string(), named("Ann", "ann@example.com", "User")),
            ]
            .into(),
            absent: [APP, OLD, ANN, NONE].map(String::from).into(),
            why,
            needs: Vec::new(),
        }
    }

    #[tokio::test]
    async fn an_id_gets_the_name_from_entra_and_says_when_the_account_is_gone() {
        let db = DbHandle::from_dsn_opt(None, Default::default());
        let read = Accounts::read(&db, [APP, NONE, "ann@example.com", ""].into_iter(), |ids| async move {
            assert_eq!(ids.len(), 6, "only IDs, each as an app, a deleted app and a person");
            asked("")
        })
        .await;
        let said = |account: &str| {
            let who = read.describe(account);
            let text = |key: &str| who[key].as_str().unwrap_or("").to_string();
            (text("by"), text("account"), who["account_named"] == true, who["account_gone"] == true, read.label(account))
        };
        let row = |by: &str, name: &str, named, gone, label: &str| (by.to_string(), name.to_string(), named, gone, label.to_string());
        assert_eq!(said(APP), row("service", "deploy-app", true, false, "deploy-app (11111111)"));
        assert_eq!(said(OLD), row("service", "old-app", true, true, "old-app (22222222)"));
        assert_eq!(said(ANN), row("person", "ann", true, false, "ann (33333333)"));
        assert_eq!(said(NONE), row("service", "44444444", false, true, "ID 44444444"));
        assert_eq!(said("ann@example.com"), row("person", "ann", true, false, "ann"));
        assert_eq!(said("azure policy").1, "azure policy");
        assert_eq!(said("").0, "system");
    }

    #[tokio::test]
    async fn an_account_is_not_called_gone_when_entra_did_not_answer_everything() {
        let db = DbHandle::from_dsn_opt(None, Default::default());
        let read = Accounts::read(&db, [NONE].into_iter(), |_| async { asked("denied") }).await;
        assert_eq!(read.describe(NONE)["account_gone"], false);
        assert_eq!(read.unread()["why"], "denied");
    }
}
