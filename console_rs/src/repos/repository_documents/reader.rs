// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the Markdown documents of one repository of GitHub, GitLab or Azure DevOps.
//!
//! Every request goes to the fixed address of the service, and all but the making of an issue are a GET. Redirects are not followed, so a token
//! never leaves that address. Answers are bounded in size and time.

use std::{collections::HashMap, time::Duration};

use fdai_http_runtime::{
    base64::{engine::general_purpose::STANDARD, Engine as _},
    http_body_util::{BodyExt as _, Full, Limited},
    hyper::{self, body::Bytes, Request, StatusCode},
    hyper_rustls::HttpsConnectorBuilder,
    hyper_util::{client::legacy::Client, rt::TokioExecutor},
};
use serde_json::Value;

/// How many documents one connection brings at most.
pub const MAX_FILES: usize = 40;
const MAX_FILE_BYTES: usize = 256 * 1024;
const MAX_LIST_BYTES: usize = 8 * 1024 * 1024;
const MAX_LIST_PAGES: usize = 20;
const LIST_PAGE: usize = 100;
const REQUEST_TIME: Duration = Duration::from_secs(15);
const WHOLE_TIME: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    GitHub,
    GitLab,
    AzureDevOps,
}

impl Service {
    pub const ALL: [Self; 3] = [Self::GitHub, Self::GitLab, Self::AzureDevOps];

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|service| service.id() == id)
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::AzureDevOps => "azure-devops",
        }
    }

    fn token_setting(self) -> &'static str {
        match self {
            Self::GitHub => "FDAI_REPOSITORY_GITHUB_TOKEN",
            Self::GitLab => "FDAI_REPOSITORY_GITLAB_TOKEN",
            Self::AzureDevOps => "FDAI_REPOSITORY_AZURE_DEVOPS_TOKEN",
        }
    }

    /// The read-only token that an owner saved in the settings.
    pub fn token(self) -> Option<String> {
        let saved = fdai_contracts::runtime_settings::var(self.token_setting()).ok()?;
        Some(saved.trim().to_string()).filter(|token| !token.is_empty())
    }

    fn signed(self, request: hyper::http::request::Builder, token: &str) -> hyper::http::request::Builder {
        match self {
            Self::GitHub => request.header("authorization", format!("Bearer {token}")),
            Self::GitLab => request.header("private-token", token),
            Self::AzureDevOps => request.header("authorization", format!("Basic {}", STANDARD.encode(format!(":{token}")))),
        }
    }

    /// The address of the service. A company server is set in the settings and must use HTTPS.
    pub fn address(self) -> String {
        let (setting, public) = match self {
            Self::GitHub => ("FDAI_REPOSITORY_GITHUB_API", "https://api.github.com"),
            Self::GitLab => ("FDAI_REPOSITORY_GITLAB_API", "https://gitlab.com/api/v4"),
            Self::AzureDevOps => return String::from("https://dev.azure.com"),
        };
        fdai_contracts::runtime_settings::var(setting)
            .ok()
            .map(|saved| saved.trim().trim_end_matches('/').to_string())
            .filter(|saved| saved.starts_with("https://"))
            .unwrap_or_else(|| public.to_string())
    }
}

/// One place that FDAI reads: a repository, a branch (empty for the default one) and a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub service: Service,
    pub repository: String,
    pub branch: String,
    pub folder: String,
}

fn is_name(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 128
        && !matches!(part, "." | "..")
        && !part.chars().any(|c| c.is_control() || "\\?#%:*\"<>|@".contains(c))
}

impl Place {
    /// Accepts the short name, such as `owner/repository`, and the address from a browser.
    pub fn parse(service: &str, repository: &str, branch: &str, folder: &str) -> Result<Self, &'static str> {
        let service = Service::parse(service).ok_or("repository_service_unknown")?;
        let typed = repository.trim();
        let short = match typed.strip_prefix("https://") {
            Some(address) => address.split_once('/').map_or("", |(_, path)| path),
            None => typed,
        };
        let short = short.trim_matches('/').trim_end_matches(".git").replace("/_git/", "/").replace("%20", " ");
        let parts: Vec<&str> = short.split('/').collect();
        let counted = match service {
            Service::GitHub => parts.len() == 2,
            Service::GitLab => (2..=12).contains(&parts.len()),
            Service::AzureDevOps => parts.len() == 3,
        };
        if !counted || !parts.iter().all(|part| is_name(part)) {
            return Err("repository_name_invalid");
        }
        let (branch, folder) = (branch.trim(), folder.trim().trim_matches('/'));
        let is_path = |text: &str| text.is_empty() || (text.len() <= 200 && text.split('/').all(is_name));
        if !is_path(branch) {
            return Err("repository_branch_invalid");
        }
        if !is_path(folder) {
            return Err("repository_folder_invalid");
        }
        Ok(Self { service, repository: short.clone(), branch: branch.to_string(), folder: folder.to_string() })
    }
}

/// One document. `text` is `None` when the stored copy is still the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub version: String,
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub branch: String,
    pub commit: String,
    pub files: Vec<File>,
    /// Documents that were not read: over the limit, too large, or not text.
    pub left_out: usize,
}

/// Escapes one part of an address. A slash is escaped too.
pub(in crate::repos) fn escaped(text: &str) -> String {
    use std::fmt::Write as _;
    text.bytes().fold(String::new(), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
        out
    })
}

pub(super) struct Reader<'a> {
    pub place: &'a Place,
    pub base: String,
    pub token: Option<&'a str>,
}

pub(super) enum Stop {
    Because(&'static str),
    TooLarge,
    /// The service sends to another address. Only the download of an archive follows it, without the token.
    Moved(String),
}

impl From<&'static str> for Stop {
    fn from(code: &'static str) -> Self {
        Self::Because(code)
    }
}

impl Reader<'_> {
    pub(super) async fn get(&self, path: &str, accept: &str, limit: usize) -> Result<Vec<u8>, Stop> {
        let found = self.get_at(&format!("{}{path}", self.base), self.token, accept, limit, REQUEST_TIME).await;
        found.map_err(|stop| match stop {
            Stop::Moved(_) if self.place.service == Service::AzureDevOps => "repository_no_access".into(),
            Stop::Moved(_) => "repository_moved".into(),
            stop => stop,
        })
    }

    pub(super) async fn get_at(&self, address: &str, token: Option<&str>, accept: &str, limit: usize, time: Duration) -> Result<Vec<u8>, Stop> {
        let mut request = Request::builder()
            .uri(address)
            .header("accept", accept)
            .header("user-agent", "fdai-console-documents/1.0");
        if let Some(token) = token {
            request = self.place.service.signed(request, token);
        }
        let request = request.body(Full::new(Bytes::new())).map_err(|_| "repository_token_invalid")?;
        let https = HttpsConnectorBuilder::new().with_webpki_roots().https_or_http().enable_http1().build();
        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
        let answer = tokio::time::timeout(time, client.request(request))
            .await
            .map_err(|_| "repository_unreachable")?
            .map_err(|_| "repository_unreachable")?;
        let used_up = answer.headers().get("x-ratelimit-remaining").is_some_and(|left| left == "0");
        match answer.status() {
            StatusCode::OK => {}
            StatusCode::TOO_MANY_REQUESTS => return Err("repository_limit_reached".into()),
            StatusCode::FORBIDDEN if used_up => return Err("repository_limit_reached".into()),
            // Azure DevOps answers a request without rights with its sign-in page.
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NON_AUTHORITATIVE_INFORMATION => {
                return Err("repository_no_access".into())
            }
            status if status.is_redirection() => {
                let to = answer.headers().get("location").and_then(|to| to.to_str().ok()).unwrap_or_default();
                return Err(Stop::Moved(to.to_string()));
            }
            StatusCode::NOT_FOUND | StatusCode::GONE => return Err("repository_not_found".into()),
            // GitHub: the repository is empty (409), or the branch does not exist (422).
            StatusCode::CONFLICT => return Err("repository_empty".into()),
            StatusCode::UNPROCESSABLE_ENTITY => return Err("repository_branch_unknown".into()),
            _ => return Err("repository_unreachable".into()),
        }
        let body = tokio::time::timeout(time, Limited::new(answer.into_body(), limit).collect())
            .await
            .map_err(|_| "repository_unreachable")?
            .map_err(|_| Stop::TooLarge)?;
        Ok(body.to_bytes().to_vec())
    }

    /// Sends once and never again. Answers the status and the body, or `None` when it may have arrived without an answer.
    pub(super) async fn send(&self, path: &str, kind: &str, body: String) -> Result<Option<(StatusCode, Value)>, &'static str> {
        let request = Request::builder().method("POST").uri(format!("{}{path}", self.base))
            .header("accept", "application/json").header("content-type", kind).header("user-agent", "fdai-console-documents/1.0");
        let request = self.place.service.signed(request, self.token.ok_or("repository_token_missing")?);
        let request = request.body(Full::new(Bytes::from(body))).map_err(|_| "repository_token_invalid")?;
        let https = HttpsConnectorBuilder::new().with_webpki_roots().https_or_http().enable_http1().build();
        let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
        let answer = match tokio::time::timeout(REQUEST_TIME, client.request(request)).await {
            Ok(Ok(answer)) => answer,
            // Without a connection nothing left this computer.
            Ok(Err(problem)) if problem.is_connect() => return Err("repository_unreachable"),
            _ => return Ok(None),
        };
        let status = answer.status();
        let body = tokio::time::timeout(REQUEST_TIME, Limited::new(answer.into_body(), MAX_LIST_BYTES).collect()).await;
        let body = body.ok().and_then(Result::ok).map(|body| serde_json::from_slice(&body.to_bytes()).unwrap_or(Value::Null));
        Ok(Some((status, body.unwrap_or(Value::Null))))
    }

    pub(super) async fn json(&self, path: &str) -> Result<Value, &'static str> {
        match self.get(path, "application/json", MAX_LIST_BYTES).await {
            Ok(body) => serde_json::from_slice(&body).map_err(|_| "repository_answer_unreadable"),
            Err(Stop::Because(code)) => Err(code),
            Err(Stop::TooLarge) => Err("repository_too_large"),
            Err(Stop::Moved(_)) => Err("repository_moved"),
        }
    }

    pub(super) fn root(&self) -> String {
        let name = &self.place.repository;
        match self.place.service {
            Service::GitHub => format!("/repos/{name}"),
            Service::GitLab => format!("/projects/{}", escaped(name)),
            Service::AzureDevOps => {
                let parts: Vec<String> = name.split('/').map(escaped).collect();
                format!("/{}/{}/_apis/git/repositories/{}", parts[0], parts[1], parts[2])
            }
        }
    }

    /// The branch to read. The first request also shows whether the repository can be read at all.
    pub(super) async fn branch(&self) -> Result<String, &'static str> {
        let query = if self.place.service == Service::AzureDevOps { "?api-version=7.1" } else { "" };
        let about = self.json(&format!("{}{query}", self.root())).await?;
        if !self.place.branch.is_empty() {
            return Ok(self.place.branch.clone());
        }
        let key = if self.place.service == Service::AzureDevOps { "defaultBranch" } else { "default_branch" };
        let name = about[key].as_str().unwrap_or_default();
        let name = name.strip_prefix("refs/heads/").unwrap_or(name);
        if name.is_empty() { Err("repository_empty") } else { Ok(name.to_string()) }
    }

    /// The repository itself was found before, so "not found" is about the branch here.
    pub(super) async fn commit(&self, branch: &str) -> Result<String, &'static str> {
        let found = self.commit_of(branch).await;
        found.map_err(|code| if code == "repository_not_found" { "repository_branch_unknown" } else { code })
    }

    pub(super) async fn commit_of(&self, branch: &str) -> Result<String, &'static str> {
        let (root, name) = (self.root(), escaped(branch));
        let found = match self.place.service {
            // This form answers with the number alone, not with the whole change.
            Service::GitHub => {
                let path = format!("{root}/commits/{name}");
                match self.get(&path, "application/vnd.github.sha", 1024).await {
                    Ok(body) => Value::String(String::from_utf8_lossy(&body).trim().to_string()),
                    Err(Stop::Because(code)) => return Err(code),
                    Err(Stop::TooLarge | Stop::Moved(_)) => return Err("repository_answer_unreadable"),
                }
            }
            Service::GitLab => self.json(&format!("{root}/repository/commits/{name}")).await?["id"].take(),
            Service::AzureDevOps => {
                let query = format!("searchCriteria.itemVersion.version={name}&searchCriteria.$top=1&api-version=7.1");
                self.json(&format!("{root}/commits?{query}")).await?["value"][0]["commitId"].take()
            }
        };
        let id = found.as_str().unwrap_or_default();
        let is_commit = (7..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit());
        if is_commit { Ok(id.to_string()) } else { Err("repository_branch_unknown") }
    }

    /// Path, version and size (0 when the service does not say) of every file.
    async fn list(&self, commit: &str) -> Result<Vec<(String, String, u64)>, &'static str> {
        let root = self.root();
        let mut found = Vec::new();
        let mut add = |rows: &Value, path: &str, id: &str, kind: &str| {
            for row in rows.as_array().into_iter().flatten().filter(|row| row[kind] == "blob") {
                if let (Some(path), Some(id)) = (row[path].as_str(), row[id].as_str()) {
                    if id.bytes().all(|b| b.is_ascii_hexdigit()) {
                        found.push((path.trim_start_matches('/').to_string(), id.to_string(), row["size"].as_u64().unwrap_or(0)));
                    }
                }
            }
        };
        match self.place.service {
            Service::GitHub => {
                let tree = self.json(&format!("{root}/git/trees/{commit}?recursive=1")).await?;
                add(&tree["tree"], "path", "sha", "type");
                // An incomplete list would look like deleted documents.
                if tree["truncated"] == true {
                    return Err("repository_too_large");
                }
            }
            Service::GitLab => {
                for page in 1..=MAX_LIST_PAGES + 1 {
                    if page > MAX_LIST_PAGES {
                        return Err("repository_too_large");
                    }
                    let folder = if self.place.folder.is_empty() { String::new() } else { format!("&path={}", escaped(&self.place.folder)) };
                    let query = format!("recursive=true&per_page={LIST_PAGE}&page={page}&ref={commit}{folder}");
                    let rows = match self.json(&format!("{root}/repository/tree?{query}")).await {
                        // GitLab answers a folder that does not exist this way.
                        Err("repository_not_found") => break,
                        rows => rows?,
                    };
                    add(&rows, "path", "id", "type");
                    if rows.as_array().map_or(0, Vec::len) < LIST_PAGE {
                        break;
                    }
                }
            }
            Service::AzureDevOps => {
                let query = format!("recursionLevel=Full&versionDescriptor.version={commit}&versionDescriptor.versionType=commit&api-version=7.1");
                let rows = self.json(&format!("{root}/items?{query}")).await?;
                add(&rows["value"], "path", "objectId", "gitObjectType");
            }
        }
        Ok(found)
    }

    /// The text of one file, or `None` when it is too large or not text.
    async fn text(&self, version: &str) -> Result<Option<String>, &'static str> {
        let root = self.root();
        let (path, accept) = match self.place.service {
            Service::GitHub => (format!("{root}/git/blobs/{version}"), "application/vnd.github.raw+json"),
            Service::GitLab => (format!("{root}/repository/blobs/{version}/raw"), "text/plain"),
            Service::AzureDevOps => (format!("{root}/blobs/{version}?api-version=7.1"), "application/octet-stream"),
        };
        match self.get(&path, accept, MAX_FILE_BYTES).await {
            Ok(body) => Ok(String::from_utf8(body).ok().filter(|text| !text.contains('\0'))),
            Err(Stop::TooLarge) => Ok(None),
            Err(Stop::Because(code)) => Err(code),
            Err(Stop::Moved(_)) => Err("repository_moved"),
        }
    }
}

/// Documents that describe the project itself, not its operation.
fn is_document(path: &str, folder: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let inside = folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'));
    let skipped_folder = lower.split('/').any(|part| part.starts_with('.') || matches!(part, "node_modules" | "vendor" | "third_party"));
    let about_project = ["license", "changelog", "code_of_conduct", "contributing"].iter().any(|word| name.starts_with(word));
    inside && !skipped_folder && !about_project && (name.ends_with(".md") || name.ends_with(".markdown"))
}

/// Operating documents come first, then the ones near the top.
fn rank(path: &str) -> (bool, usize, String) {
    let lower = path.to_ascii_lowercase();
    let operating = ["runbook", "playbook", "ops", "operation", "incident", "docs/"].iter().any(|word| lower.contains(word));
    (!operating, lower.matches('/').count(), lower)
}

/// Reads a place. `known` holds the versions of the stored copies, which are not read again.
pub async fn read(place: &Place, base: &str, token: Option<&str>, known: &HashMap<String, String>) -> Result<Reading, &'static str> {
    let reader = Reader { place, base: base.trim_end_matches('/').to_string(), token };
    let work = async {
        let branch = reader.branch().await?;
        let commit = reader.commit(&branch).await?;
        let mut listed = reader.list(&commit).await?;
        listed.retain(|(path, _, _)| is_document(path, &place.folder));
        listed.sort_by_key(|(path, _, _)| rank(path));
        let mut reading = Reading { branch, commit, files: Vec::new(), left_out: listed.len().saturating_sub(MAX_FILES) };
        for (path, version, size) in listed.into_iter().take(MAX_FILES) {
            let same = known.get(&path) == Some(&version);
            let text = if same || size > MAX_FILE_BYTES as u64 { None } else { reader.text(&version).await? };
            if same || text.as_ref().is_some_and(|text| !text.trim().is_empty()) {
                reading.files.push(File { path, version, text });
            } else {
                reading.left_out += 1;
            }
        }
        Ok(reading)
    };
    tokio::time::timeout(WHOLE_TIME, work).await.unwrap_or(Err("repository_too_slow"))
}

#[cfg(test)]
#[path = "reader_tests.rs"]
pub(super) mod tests;
