// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Makes one issue (GitHub, GitLab) or one work item (Azure DevOps) at a connected repository. An owner allows
//! it for each connection, and a person sends each one. Nothing else of the repository is ever changed.

use fdai_http_runtime::hyper::StatusCode;
use serde_json::{json, Map, Value};

use super::reader::{escaped, Reader};
use super::{load, place_of, Place, Service};
use crate::db::DbHandle;

/// Work items that a person does not write by hand.
const OF_TOOLS: [&str; 5] = ["Test ", "Shared ", "Code Review ", "Feedback ", "Epic"];

/// Where issues may be made.
pub struct Target {
    /// Id of the connection.
    pub id: String,
    pub place: Place,
    base: String,
}

/// How the sending ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Made {
    Done(Option<String>),
    /// The service did not take it, in its own words.
    Refused(String),
    NotSent(&'static str),
    /// It left, and no usable answer came back.
    Unknown,
}

/// The connected repositories whose owner allowed issues. Two folders of one repository are one place.
pub async fn targets(db: &DbHandle) -> Vec<Target> {
    let mut found: Vec<Target> = Vec::new();
    for (id, saved) in load(db).await.unwrap_or_default() {
        let Ok(place) = place_of(&saved) else { continue };
        if saved["with_issues"] == true && !found.iter().any(|one| one.name() == Target::name_of(&place)) {
            found.push(Target { base: place.service.address(), id, place });
        }
    }
    found
}

impl Target {
    /// Work items belong to the project and not to one repository of it.
    fn name_of(place: &Place) -> String {
        let (service, short) = match place.service {
            Service::GitHub => ("GitHub", place.repository.as_str()),
            Service::GitLab => ("GitLab", place.repository.as_str()),
            Service::AzureDevOps => ("Azure DevOps", place.repository.rsplit_once('/').map_or("", |(project, _)| project)),
        };
        format!("{service} {short}")
    }

    #[must_use]
    pub fn name(&self) -> String {
        Self::name_of(&self.place)
    }

    #[must_use]
    pub fn address(&self) -> String {
        format!("{} {}", self.base, self.place.repository)
    }

    #[cfg(test)]
    pub(crate) fn for_test(service: &str, repository: &str) -> Self {
        let place = Place::parse(service, repository, "", "").unwrap_or_else(|code| panic!("{code}"));
        Self { id: format!("repo-{service}"), base: place.service.address(), place }
    }

    fn reader<'a>(&'a self, token: Option<&'a str>) -> Reader<'a> {
        Reader { place: &self.place, base: self.base.trim_end_matches('/').to_string(), token }
    }

    /// The inputs of the form, in the way of a tool of an outside server.
    ///
    /// # Errors
    /// A code when Azure DevOps does not tell the kinds of work items of the project.
    pub async fn inputs(&self) -> Result<Value, &'static str> {
        let token = self.place.service.token().ok_or("repository_token_missing")?;
        let words = json!({"type": "string"});
        let list = json!({"type": "array", "items": {"type": "string"}});
        Ok(match self.place.service {
            Service::GitHub => json!({"required": ["title"], "properties": {"title": words, "body": words, "labels": list}}),
            Service::GitLab => json!({"required": ["title"], "properties": {"title": words, "description": words, "labels": list}}),
            Service::AzureDevOps => {
                let reader = self.reader(Some(&token));
                let all = reader.json(&format!("{}/_apis/wit/workitemtypes?api-version=7.1", reader.devops_project())).await?;
                let kinds: Vec<&str> = all["value"].as_array().into_iter().flatten().filter(|one| one["isDisabled"] != true).filter_map(|one| one["name"].as_str())
                    .filter(|name| !OF_TOOLS.iter().any(|start| name.starts_with(start))).take(40).collect();
                if kinds.is_empty() {
                    return Err("repository_answer_unreadable");
                }
                json!({"required": ["issueTypeName", "title"], "properties": {"issueTypeName": {"type": "string", "enum": kinds}, "title": words, "description": words, "tags": list}})
            }
        })
    }

    /// Sends one issue once. `html` is the same text for Azure DevOps, which stores no Markdown.
    pub async fn make(&self, given: &Map<String, Value>, html: &str) -> Made {
        let Some(token) = self.place.service.token() else { return Made::NotSent("repository_token_missing") };
        make_at(&self.reader(Some(&token)), given, html).await
    }
}

/// The state of an entry as its service names it, and whether nothing is left to do there.
#[derive(Debug, PartialEq, Eq)]
pub struct State {
    pub word: String,
    pub done: bool,
}

impl Target {
    /// Reads how one issue or work item stands now.
    ///
    /// # Errors
    /// Why it could not be read, as a code.
    pub async fn state(&self, number: &str) -> Result<State, &'static str> {
        let token = self.place.service.token().ok_or("repository_token_missing")?;
        state_at(&self.reader(Some(&token)), number).await
    }
}

async fn state_at(reader: &Reader<'_>, number: &str) -> Result<State, &'static str> {
    if number.is_empty() || number.len() > 12 || !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err("entry_key_unknown");
    }
    let path = match reader.place.service {
        Service::GitHub | Service::GitLab => format!("{}/issues/{number}", reader.root()),
        Service::AzureDevOps => format!("{}/_apis/wit/workitems/{number}?fields=System.State&api-version=7.1", reader.devops_project()),
    };
    let answer = reader.json(&path).await.map_err(|code| if code == "repository_not_found" { "entry_not_found" } else { code })?;
    state_of(&answer).ok_or("repository_answer_unreadable")
}

/// The state in the answer of any of these services. Azure DevOps lets a team name its own states, so the
/// usual last ones are known here and another one counts as open.
#[must_use]
pub fn state_of(answer: &Value) -> Option<State> {
    let word = answer["state"].as_str().or(answer["fields"]["System.State"].as_str())?.trim();
    let done = ["closed", "done", "completed", "resolved", "removed"].contains(&word.to_lowercase().as_str());
    let word = if answer["state_reason"] == "not_planned" { "not planned" } else { word };
    (!word.is_empty()).then(|| State { word: word.chars().take(60).collect(), done })
}

fn joined(given: &Map<String, Value>, key: &str, by: &str) -> Option<Value> {
    let all: Vec<&str> = given.get(key)?.as_array()?.iter().filter_map(Value::as_str).collect();
    Some(json!(all.join(by)))
}

async fn make_at(reader: &Reader<'_>, given: &Map<String, Value>, html: &str) -> Made {
    let value = |key: &str| given.get(key).cloned().unwrap_or(Value::Null);
    let (path, kind, body) = match reader.place.service {
        Service::GitHub => (format!("{}/issues", reader.root()), "application/json", json!(given)),
        Service::GitLab => {
            let body = json!({"title": value("title"), "description": value("description"), "labels": joined(given, "labels", ",")});
            (format!("{}/issues", reader.root()), "application/json", body)
        }
        Service::AzureDevOps => {
            let kind = given.get("issueTypeName").and_then(Value::as_str).unwrap_or_default();
            let add = |field: &str, value: Value| json!({"op": "add", "path": format!("/fields/{field}"), "value": value});
            let mut all = vec![add("System.Title", value("title"))];
            if !html.is_empty() {
                all.push(add("System.Description", json!(html)));
                // A bug shows this field in place of the description.
                if kind == "Bug" {
                    all.push(add("Microsoft.VSTS.TCM.ReproSteps", json!(html)));
                }
            }
            all.extend(joined(given, "tags", "; ").map(|tags| add("System.Tags", tags)));
            (format!("{}/_apis/wit/workitems/${}?api-version=7.1", reader.devops_project(), escaped(kind)), "application/json-patch+json", json!(all))
        }
    };
    match reader.send(&path, kind, body.to_string()).await {
        Err(code) => Made::NotSent(code),
        Ok(None) => Made::Unknown,
        Ok(Some((status, answer))) => made_of(status, &answer),
    }
}

fn made_of(status: StatusCode, answer: &Value) -> Made {
    match status {
        StatusCode::OK | StatusCode::CREATED => {
            let link = [&answer["html_url"], &answer["web_url"], &answer["_links"]["html"]["href"]].into_iter().find_map(Value::as_str);
            Made::Done(link.filter(|link| link.starts_with("https://") && link.len() <= 500).map(String::from))
        }
        StatusCode::TOO_MANY_REQUESTS => Made::NotSent("too_many_requests"),
        // Services hide a place from a token without the right to write there. Azure DevOps shows its sign-in page.
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::NON_AUTHORITATIVE_INFORMATION => Made::NotSent("repository_may_not_write"),
        status if status.is_redirection() => Made::NotSent("repository_may_not_write"),
        status if status.is_client_error() => {
            let said = if answer["message"].is_null() { &answer["error"] } else { &answer["message"] };
            Made::Refused(said.as_str().map_or_else(|| if said.is_null() { status.to_string() } else { said.to_string() }, String::from))
        }
        _ => Made::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::repository_documents::reader::tests::Fake;

    fn given(more: Value) -> Map<String, Value> {
        more.as_object().cloned().unwrap_or_default()
    }

    #[tokio::test]
    async fn one_issue_is_made_at_each_service() {
        let fake = Fake::start().await;
        let asked = |service: &str, repository: &str| Place::parse(service, repository, "", "").expect("place");
        fake.answer("/repos/acme/ops/issues", 201, json!({"url": "https://api.github.com/x", "html_url": "https://github.com/acme/ops/issues/7"}));
        fake.answer("/projects/team%2Fshop/issues", 201, json!({"web_url": "https://gitlab.com/team/shop/-/issues/3"}));
        fake.answer("/org/My%20Project/_apis/wit/workitems/$Product%20Backlog%20Item?api-version=7.1", 200, json!({"url": "https://dev.azure.com/_apis/1", "_links": {"html": {"href": "https://dev.azure.com/org/p/_workitems/edit/1"}}}));
        fake.answer("/org/My%20Project/_apis/wit/workitems/$Bug?api-version=7.1", 200, json!({}));
        for (place, form, link) in [
            (asked("github", "acme/ops"), json!({"title": "A", "body": "**b**", "labels": ["bug"]}), Some("https://github.com/acme/ops/issues/7")),
            (asked("gitlab", "team/shop"), json!({"title": "A", "description": "b", "labels": ["bug", "slow"]}), Some("https://gitlab.com/team/shop/-/issues/3")),
            (asked("azure-devops", "org/My Project/shop"), json!({"title": "A", "issueTypeName": "Product Backlog Item", "tags": ["a", "b"]}), Some("https://dev.azure.com/org/p/_workitems/edit/1")),
            (asked("azure-devops", "org/My Project/shop"), json!({"title": "A", "issueTypeName": "Bug"}), None),
        ] {
            let reader = Reader { place: &place, base: fake.base.clone(), token: Some("t0ken") };
            assert_eq!(make_at(&reader, &given(form), "<b>b</b>").await, Made::Done(link.map(String::from)));
        }
        let sent = fake.sent.lock().expect("lock").clone();
        assert_eq!(sent[0], json!({"title": "A", "body": "**b**", "labels": ["bug"]}).to_string());
        assert!(sent[1].contains(r#""labels":"bug,slow""#), "{}", sent[1]);
        assert!(sent[2].contains(r#""path":"/fields/System.Tags","value":"a; b""#) && !sent[2].contains("ReproSteps"), "{}", sent[2]);
        assert!(sent[3].contains("ReproSteps") && !sent[3].contains("System.Tags"), "{}", sent[3]);
        assert_eq!(fake.asked.lock().expect("lock").len(), 4, "each one is sent once");
    }

    #[tokio::test]
    async fn the_state_of_an_entry_comes_back_from_each_service() {
        let fake = Fake::start().await;
        fake.answer("/repos/acme/ops/issues/7", 200, json!({"number": 7, "state": "closed", "state_reason": "not_planned"}));
        fake.answer("/projects/team%2Fshop/issues/3", 200, json!({"iid": 3, "state": "opened"}));
        fake.answer("/org/My%20Project/_apis/wit/workitems/1?fields=System.State&api-version=7.1", 200, json!({"id": 1, "fields": {"System.State": "Resolved"}}));
        let of = |service: &str, repository: &str, number: &str| {
            let (place, base, number) = (Place::parse(service, repository, "", "").expect("place"), fake.base.clone(), number.to_string());
            async move { state_at(&Reader { place: &place, base, token: Some("t0ken") }, &number).await.map(|found| (found.word, found.done)) }
        };
        assert_eq!(of("github", "acme/ops", "7").await, Ok(("not planned".into(), true)));
        assert_eq!(of("gitlab", "team/shop", "3").await, Ok(("opened".into(), false)));
        assert_eq!(of("azure-devops", "org/My Project/shop", "1").await, Ok(("Resolved".into(), true)));
        assert_eq!(of("github", "acme/ops", "8").await, Err("entry_not_found"));
        assert_eq!(of("github", "acme/ops", "7/../../x").await, Err("entry_key_unknown"));
    }

    #[test]
    fn a_refusal_says_why_and_an_unclear_end_is_not_called_lost() {
        let of = |status: u16, answer: Value| made_of(StatusCode::from_u16(status).expect("status"), &answer);
        assert_eq!(of(400, json!({"message": "TF401320: Rule Error for field Reason"})), Made::Refused(String::from("TF401320: Rule Error for field Reason")));
        assert_eq!(of(422, json!({"message": {"title": ["is too long"]}})), Made::Refused(String::from(r#"{"title":["is too long"]}"#)));
        assert_eq!(of(410, json!({"message": "Issues are disabled for this repo"})), Made::Refused(String::from("Issues are disabled for this repo")));
        for status in [203, 302, 401, 403, 404] {
            assert_eq!(of(status, Value::Null), Made::NotSent("repository_may_not_write"), "{status}");
        }
        assert_eq!(of(502, Value::Null), Made::Unknown);
        assert_eq!(of(201, json!({"html_url": "javascript:alert(1)"})), Made::Done(None));
    }

    #[test]
    fn work_items_belong_to_the_project() {
        let target = Target::for_test("azure-devops", "org/My Project/shop");
        assert_eq!(target.name(), "Azure DevOps org/My Project");
    }
}
