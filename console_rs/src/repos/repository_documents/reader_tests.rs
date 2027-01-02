// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{extract::{OriginalUri, State}, http::HeaderMap, response::{IntoResponse as _, Response}, Router};

use super::*;

const COMMIT: &str = "9f1c2ab49f1c2ab49f1c2ab49f1c2ab49f1c2ab4";

type Answers = HashMap<String, (u16, Vec<u8>)>;

/// A stand-in for the three services on this machine. It answers fixed paths and keeps what was asked.
pub struct Fake {
    pub base: String,
    pub asked: Arc<Mutex<Vec<String>>>,
    /// What came with a POST.
    pub sent: Arc<Mutex<Vec<String>>>,
    answers: Arc<Mutex<Answers>>,
}

type Shared = (Arc<Mutex<Answers>>, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<String>>>);

async fn reply(State((answers, asked, sent_bodies)): State<Shared>, OriginalUri(uri): OriginalUri, headers: HeaderMap, body: String) -> Response {
    let sent = ["authorization", "private-token"].iter().find_map(|name| headers.get(*name)?.to_str().ok()).unwrap_or("-");
    asked.lock().expect("lock").push(format!("{uri} {sent}"));
    if !body.is_empty() {
        sent_bodies.lock().expect("lock").push(body);
    }
    let found = answers.lock().expect("lock").get(&uri.to_string()).cloned();
    let (status, body) = found.unwrap_or((404, Vec::new()));
    let status = StatusCode::from_u16(status).expect("status");
    if status.is_redirection() {
        return (status, [("location", String::from_utf8(body).expect("address"))]).into_response();
    }
    (status, body).into_response()
}

impl Fake {
    pub async fn start() -> Self {
        let (answers, asked, sent) = <Shared>::default();
        let app = Router::new().fallback(reply).with_state((answers.clone(), asked.clone(), sent.clone()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { base, asked, sent, answers }
    }

    pub fn answer(&self, path: &str, status: u16, body: impl ToString) {
        self.answers.lock().expect("lock").insert(path.to_string(), (status, body.to_string().into_bytes()));
    }

    pub fn answer_bytes(&self, path: &str, body: Vec<u8>) {
        self.answers.lock().expect("lock").insert(path.to_string(), (200, body));
    }

    /// Makes a GitHub repository with these files (path, version, text).
    pub fn github(&self, commit: &str, files: &[(&str, &str, &str)]) {
        self.answer("/repos/acme/ops", 200, r#"{"default_branch": "main"}"#);
        self.answer("/repos/acme/ops/commits/main", 200, commit);
        let tree: Vec<Value> = files.iter()
            .map(|(path, version, _)| serde_json::json!({ "path": path, "type": "blob", "sha": version, "size": 10 }))
            .collect();
        self.answer(&format!("/repos/acme/ops/git/trees/{commit}?recursive=1"), 200, serde_json::json!({ "tree": tree }));
        for (_, version, text) in files {
            self.answer(&format!("/repos/acme/ops/git/blobs/{version}"), 200, text);
        }
    }
}

fn place(service: &str, repository: &str) -> Place {
    Place::parse(service, repository, "", "").expect("place")
}

#[test]
fn a_place_is_a_name_or_an_address_and_nothing_else() {
    for (service, typed, name) in [
        ("github", " https://github.com/acme/ops.git ", "acme/ops"),
        ("gitlab", "group/team/ops", "group/team/ops"),
        ("azure-devops", "https://dev.azure.com/org/My%20Project/_git/ops", "org/My Project/ops"),
    ] {
        assert_eq!(place(service, typed).repository, name);
    }
    for (service, typed) in [
        ("github", "ops"), ("github", "a/b/c"), ("github", "acme/.."), ("github", "acme/ops?x=1"),
        ("github", "acme/%2e%2e"), ("gitlab", "ops"), ("azure-devops", "org/ops"), ("github", "http://github.com/acme/ops"),
    ] {
        assert_eq!(Place::parse(service, typed, "", ""), Err("repository_name_invalid"), "{typed}");
    }
    assert_eq!(Place::parse("svn", "a/b", "", ""), Err("repository_service_unknown"));
    assert_eq!(Place::parse("github", "a/b", "x/../y", ""), Err("repository_branch_invalid"));
    assert_eq!(Place::parse("github", "a/b", "", "../etc"), Err("repository_folder_invalid"));
}

#[test]
fn only_documents_about_operation_are_read() {
    for path in ["README.md", "docs/Runbook.MD", "guide.markdown"] {
        assert!(is_document(path, ""), "{path}");
    }
    for path in ["main.tf", "notes.txt", ".github/ISSUE.md", "vendor/x/README.md", "LICENSE.md", "CHANGELOG.md"] {
        assert!(!is_document(path, ""), "{path}");
    }
    assert!(is_document("docs/a.md", "docs") && !is_document("docs2/a.md", "docs"));
}

#[tokio::test]
async fn github_documents_are_read_once() {
    let fake = Fake::start().await;
    fake.github(COMMIT, &[("main.tf", "aa", "x"), ("README.md", "bb", "# Hello"), ("docs/runbooks/disk.md", "cc", "# Disk"), ("img.md", "dd", "a\0b")]);
    let place = place("github", "acme/ops");
    let read_all = read(&place, &fake.base, None, &HashMap::new()).await.expect("reading");
    assert_eq!((read_all.branch.as_str(), read_all.commit.as_str(), read_all.left_out), ("main", COMMIT, 1));
    let paths: Vec<_> = read_all.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["docs/runbooks/disk.md", "README.md"], "operating documents first");
    assert!(fake.asked.lock().expect("lock").iter().all(|asked| asked.ends_with(" -")), "no token was sent");

    let known = HashMap::from([(String::from("README.md"), String::from("bb"))]);
    let again = read(&place, &fake.base, Some("t0ken"), &known).await.expect("reading");
    assert_eq!(again.files[1].text, None, "the same version is not read again");
    assert!(fake.asked.lock().expect("lock").last().is_some_and(|asked| asked.ends_with("Bearer t0ken")));
}

#[tokio::test]
async fn gitlab_and_azure_devops_are_read() {
    let fake = Fake::start().await;
    let row = |path: &str, id: &str| format!(r#"{{"path": "{path}", "id": "{id}", "type": "blob"}}"#);
    let full: Vec<String> = (0..100).map(|i| row(&format!("src/{i}.rs"), "ab")).collect();
    let tree = format!("/projects/acme%2Fteam%2Fops/repository/tree?recursive=true&per_page=100&ref={COMMIT}");
    let page = |n: usize| tree.replace("&ref=", &format!("&page={n}&ref="));
    fake.answer("/projects/acme%2Fteam%2Fops", 200, r#"{"default_branch": "main"}"#);
    fake.answer("/projects/acme%2Fteam%2Fops/repository/commits/main", 200, format!(r#"{{"id": "{COMMIT}"}}"#));
    fake.answer(&page(1), 200, format!("[{}]", full.join(",")));
    fake.answer(&page(2), 200, format!("[{}]", row("README.md", "cd")));
    fake.answer("/projects/acme%2Fteam%2Fops/repository/blobs/cd/raw", 200, "# Lab");
    let lab = read(&place("gitlab", "acme/team/ops"), &fake.base, Some("t"), &HashMap::new()).await.expect("reading");
    assert_eq!(lab.files.len(), 1, "the second page is read too");
    assert!(fake.asked.lock().expect("lock").iter().all(|asked| asked.ends_with(" t")));

    let root = "/org/My%20Project/_apis/git/repositories/ops";
    fake.answer(&format!("{root}?api-version=7.1"), 200, r#"{"defaultBranch": "refs/heads/main"}"#);
    fake.answer(
        &format!("{root}/commits?searchCriteria.itemVersion.version=main&searchCriteria.$top=1&api-version=7.1"),
        200,
        format!(r#"{{"value": [{{"commitId": "{COMMIT}"}}]}}"#),
    );
    fake.answer(
        &format!("{root}/items?recursionLevel=Full&versionDescriptor.version={COMMIT}&versionDescriptor.versionType=commit&api-version=7.1"),
        200,
        r#"{"value": [{"path": "/", "objectId": "aa", "gitObjectType": "tree"}, {"path": "/README.md", "objectId": "ef", "gitObjectType": "blob"}]}"#,
    );
    fake.answer(&format!("{root}/blobs/ef?api-version=7.1"), 200, "# Boards");
    let boards = read(&place("azure-devops", "org/My Project/ops"), &fake.base, None, &HashMap::new()).await.expect("reading");
    assert_eq!((boards.files[0].path.as_str(), boards.files[0].text.as_deref()), ("README.md", Some("# Boards")));
}

#[tokio::test]
async fn a_repository_that_cannot_be_read_says_why() {
    let fake = Fake::start().await;
    let github = place("github", "acme/ops");
    let ask = |place: Place| {
        let base = fake.base.clone();
        async move { read(&place, &base, Some("t"), &HashMap::new()).await }
    };
    assert_eq!(ask(github.clone()).await, Err("repository_not_found"));
    for (status, code) in [(401, "repository_no_access"), (403, "repository_no_access"), (429, "repository_limit_reached"), (500, "repository_unreachable")] {
        fake.answer("/repos/acme/ops", status, "");
        assert_eq!(ask(github.clone()).await, Err(code), "{status}");
    }
    // A redirect could take the token to another address.
    fake.answer("/repos/acme/ops", 301, format!("{}/stolen", fake.base));
    assert_eq!(ask(github.clone()).await, Err("repository_moved"));
    assert!(!fake.asked.lock().expect("lock").iter().any(|asked| asked.starts_with("/stolen")));
    fake.answer("/repos/acme/ops", 200, r#"{"default_branch": "main"}"#);
    assert_eq!(ask(github.clone()).await, Err("repository_branch_unknown"));
    fake.answer("/repos/acme/ops/commits/main", 200, COMMIT);
    fake.answer(&format!("/repos/acme/ops/git/trees/{COMMIT}?recursive=1"), 200, r#"{"tree": [], "truncated": true}"#);
    assert_eq!(ask(github).await, Err("repository_too_large"), "a cut list is not a list");
    let nowhere = read(&place("github", "acme/ops"), "http://127.0.0.1:9", None, &HashMap::new()).await;
    assert_eq!(nowhere, Err("repository_unreachable"));
}

/// Reads one small public repository of each service, without an account.
#[tokio::test]
#[ignore = "needs the internet"]
async fn public_repositories_can_be_read() {
    for (service, repository) in [("github", "github/gitignore"), ("gitlab", "gitlab-org/gitlab-shell"), ("azure-devops", "dnceng-public/public/dnceng-public")] {
        let place = place(service, repository);
        let reading = read(&place, &place.service.address(), None, &HashMap::new()).await;
        println!("{service}: {:?}", reading.as_ref().map(|r| (&r.branch, r.files.iter().map(|f| (&f.path, f.text.as_ref().map(String::len))).collect::<Vec<_>>(), r.left_out)));
        assert!(reading.is_ok_and(|reading| reading.files.iter().any(|file| file.text.is_some())), "{service}");
    }
}
