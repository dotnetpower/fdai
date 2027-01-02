// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the code of a connected repository for the AI chat: where a text stands, the lines around a place,
//! and what changed between two versions. An owner allows it for each connection. Nothing is stored: the
//! files of one version stay in memory for a few minutes, so that a second look needs no second download.

use std::io::{Cursor, Read as _};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fdai_domain_core::conversation_grounding::code_reads::{without_written_secret, CodeRepository};
use serde_json::{json, Value};

use super::reader::{escaped, Reader, Stop};
use super::{load, place_of, Place, Service};
use crate::db::DbHandle;

#[path = "guide.rs"]
pub mod guide;
#[path = "runs.rs"]
mod runs;

const MAX_ARCHIVE_BYTES: usize = 80 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 48 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const DOWNLOAD_TIME: Duration = Duration::from_secs(40);
const KEEP: Duration = Duration::from_secs(600);
const MAX_HITS: usize = 40;
const HITS_PER_FILE: usize = 5;
/// The first places come with the lines around them.
const WITH_LINES: usize = 4;
const AROUND: usize = 3;
const FILE_LINES: usize = 60;
const LINE_CHARS: usize = 220;
const MAX_COMMITS: usize = 30;
const MAX_CHANGED: usize = 60;
/// Commits whose files are read when no two versions are compared.
const COMMITS_WITH_FILES: usize = 6;

/// What one read brought back, in the form of a read of Azure.
#[derive(Debug, Default)]
pub struct Found {
    pub lines: Vec<String>,
    pub total: usize,
    pub note: String,
}

type Files = Arc<Vec<(String, String)>>;
struct Kept {
    name: String,
    files: Files,
    left_out: usize,
    at: Instant,
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// The repositories whose code the chat may read.
pub async fn readable(db: &DbHandle) -> Vec<CodeRepository> {
    let all = load(db).await.unwrap_or_default();
    all.values().filter(|one| one["with_code"] == true)
        .map(|one| CodeRepository { name: text(one, "repository").to_string(), branch: text(one, "read_branch").to_string() }).collect()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

/// Carries out one read that `checked_code_read` has passed.
pub async fn read(db: &DbHandle, asked: &Value) -> Result<Found, String> {
    let all = load(db).await.map_err(|_| "the saved connections could not be read")?;
    let saved = all.values().find(|one| one["with_code"] == true && one["repository"] == asked["repository"]).ok_or("this repository is not connected, or its code may not be read")?;
    let place = place_of(saved).map_err(String::from)?;
    read_at(&place, &place.service.address(), saved["with_token"] == true, asked).await.map_err(plain)
}

/// The words for the model, which tells the person.
fn plain(code: &'static str) -> String {
    String::from(match code {
        "repository_token_missing" | "repository_token_invalid" | "repository_no_access" => "the repository refused the read: the saved read token is missing, has ended or lacks the right to read the code",
        "repository_limit_reached" => "the service of the repository allows no more requests for now. A saved read token raises the limit",
        "repository_unreachable" => "the service of the repository did not answer. The network of the Console may block it (GitHub also needs codeload.github.com)",
        "repository_too_large" => "the repository is too large to search",
        "repository_branch_unknown" => "this version is not in the repository",
        "repository_not_found" => "the repository or this version was not found",
        "code_version_unknown" => "no part of this image tag is a commit or a tag of the repository. Ask again with before and hours instead",
        "code_runs_no_access" => "the pipelines of this repository were refused: the saved read token is missing or lacks the right to read them (GitHub: Actions read, GitLab: read_api, Azure DevOps: Build read)",
        "code_file_unknown" => "there is no such text file at this version. Search for it first",
        _ => "the repository could not be read",
    })
}

async fn read_at(place: &Place, base: &str, with_token: bool, asked: &Value) -> Result<Found, &'static str> {
    let token = if with_token { Some(place.service.token().ok_or("repository_token_missing")?) } else { None };
    let reader = Reader { place, base: base.trim_end_matches('/').to_string(), token: token.as_deref() };
    if asked["kind"] == "code_changes" {
        return reader.changes(asked).await;
    }
    if asked["kind"] == "code_runs" {
        return reader.runs(asked).await;
    }
    let branch = reader.branch().await?;
    let commit = reader.commit(&branch).await?;
    let (files, left_out) = reader.files(&commit).await?;
    let mut found = if asked["kind"] == "code_file" {
        file_lines(&files, text(asked, "path"), usize::try_from(asked["line"].as_u64().unwrap_or(1)).unwrap_or(1), &|path, line| reader.link(&commit, path, line))?
    } else {
        search(&files, text(asked, "text"), text(asked, "path"), &|path, line| reader.link(&commit, path, line))
    };
    found.lines.insert(0, format!("{} at branch {branch}, commit {}. This is the newest code, which is not always what runs", place.repository, short(&commit)));
    if left_out > 0 {
        found.note = format!("{left_out} files were not searched: too large, generated, from others, or possibly secret");
    }
    Ok(found)
}

fn iso_of(seconds: i64) -> String {
    crate::repos::advisor::epoch_iso(u64::try_from(seconds).unwrap_or(0))
}

fn short(commit: &str) -> &str {
    commit.get(..10).unwrap_or(commit)
}

/// Code of others, built files and files that usually hold secrets are not read.
fn is_own_code(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let of_others = lower.split('/').any(|part| matches!(part, "node_modules" | "vendor" | "third_party" | ".git" | "dist" | "bin" | "obj" | "target" | "__pycache__" | ".terraform"));
    let built = name.ends_with(".min.js") || name.ends_with(".min.css") || name.ends_with(".map") || name.ends_with(".svg") || name.ends_with(".lock") || matches!(name, "package-lock.json" | "pnpm-lock.yaml" | "go.sum");
    let secret = name.starts_with(".env") || name.ends_with(".tfstate") || name.ends_with(".tfvars") || [".pem", ".key", ".pfx", ".p12", ".jks", ".keystore"].iter().any(|end| name.ends_with(end)) || name.starts_with("id_rsa") || name.contains("credentials");
    !of_others && !built && !secret
}

/// The text files of an archive. All three services put them into one top folder or into none.
fn opened(archive: Vec<u8>, top_folder: bool) -> Result<(Vec<(String, String)>, usize), &'static str> {
    let mut archive = zip::ZipArchive::new(Cursor::new(archive)).map_err(|_| "repository_answer_unreadable")?;
    let (mut files, mut left_out, mut size) = (Vec::new(), 0, 0);
    for at in 0..archive.len() {
        let Ok(file) = archive.by_index(at) else { left_out += 1; continue };
        if file.is_dir() {
            continue;
        }
        let Ok(name) = file.name().map(|name| name.trim_start_matches('/').to_string()) else { left_out += 1; continue };
        let path = if top_folder { name.split_once('/').map_or("", |(_, rest)| rest).to_string() } else { name };
        if path.is_empty() || !is_own_code(&path) || size >= MAX_TEXT_BYTES {
            left_out += 1;
            continue;
        }
        let mut raw = Vec::new();
        // The size in the archive is only a claim, so the reading itself is bounded.
        let whole = file.take(MAX_FILE_BYTES + 1).read_to_end(&mut raw).is_ok_and(|read| read as u64 <= MAX_FILE_BYTES);
        match String::from_utf8(raw) {
            Ok(text) if whole && !text.contains('\0') => { size += text.len(); files.push((path, text)); }
            Err(_) if whole => {}
            _ => left_out += 1,
        }
    }
    Ok((files, left_out))
}

/// Tests, documents and examples speak of an error, but the code causes it.
fn is_side(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.split(['/', '.', '_', '-']).any(|part| matches!(part, "test" | "tests" | "spec" | "docs" | "doc" | "examples" | "fixtures" | "mock" | "mocks"))
}

/// The parts of a message that stay the same, the longest first: what stands between values, quotes and brackets.
fn fixed_parts(text: &str) -> Vec<String> {
    let mut parts: Vec<String> = text.split(|c: char| c.is_ascii_digit() || "'\"`{}<>()[]:=,%$\\".contains(c)).map(|part| part.trim().trim_end_matches('.').to_string()).filter(|part| part.chars().count() >= 8).collect();
    parts.sort_by_key(|part| std::cmp::Reverse(part.chars().count()));
    parts.dedup();
    parts.truncate(4);
    parts
}

fn hits_of<'a>(files: &'a [(String, String)], wanted: &str, folder: &str) -> Vec<(&'a str, usize, &'a str)> {
    let wanted = wanted.to_lowercase();
    let inside = |path: &str| folder.is_empty() || path == folder || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'));
    files.iter().filter(|(path, _)| inside(path)).flat_map(|(path, all)| all.lines().enumerate().filter(|(_, line)| line.to_lowercase().contains(&wanted)).map(|(at, line)| (path.as_str(), at + 1, line)).collect::<Vec<_>>()).collect()
}

/// A line as the model may see it: short, without a secret, and without an order to the model.
fn safe(line: &str) -> String {
    let line = crate::domains::chat::redact_for_records(&without_written_secret(line.trim_end()));
    let line: String = line.chars().filter(|c| !c.is_control() || *c == '\t').take(LINE_CHARS).collect();
    if fdai_http_runtime::mcp_client::steers_the_model(&line) { String::from("(a line was left out here, because it tried to give orders to the AI)") } else { line }
}

fn numbered(all: &str, from: usize, to: usize, at: usize) -> Vec<String> {
    all.lines().enumerate().skip(from.saturating_sub(1)).take(to + 1 - from.max(1)).map(|(n, line)| format!("{}{} | {}", if n + 1 == at { ">" } else { " " }, n + 1, safe(line))).collect()
}

fn search(files: &[(String, String)], wanted: &str, folder: &str, link: &dyn Fn(&str, usize) -> String) -> Found {
    let mut found = Found::default();
    let mut hits = hits_of(files, wanted, folder);
    if hits.is_empty() {
        for part in fixed_parts(wanted) {
            hits = hits_of(files, &part, folder);
            if !hits.is_empty() {
                found.lines.push(format!("The whole text does not stand in the code. This part of it does: {}", safe(&part)));
                break;
            }
        }
    }
    hits.sort_by_key(|(path, line, _)| (is_side(path), *path, *line));
    found.total = hits.len();
    let mut in_file = std::collections::HashMap::<&str, usize>::new();
    for (path, line, whole) in hits {
        let before = in_file.entry(path).or_default();
        *before += 1;
        if *before > HITS_PER_FILE || found.lines.len() >= MAX_HITS * 2 {
            continue;
        }
        found.lines.push(format!("{path}:{line}: {} {}", safe(whole.trim()), link(path, line)));
        if *before == 1 && in_file.len() <= WITH_LINES {
            let all = files.iter().find(|(name, _)| name == path).map_or("", |(_, all)| all.as_str());
            found.lines.extend(numbered(all, line.saturating_sub(AROUND).max(1), line + AROUND, line));
        }
    }
    if found.total == 0 {
        found.lines.push(format!("The text stands in none of {} files. It may come from a library, from a built part, or from another repository", files.len()));
    }
    found
}

fn file_lines(files: &[(String, String)], path: &str, line: usize, link: &dyn Fn(&str, usize) -> String) -> Result<Found, &'static str> {
    let ending = format!("/{path}");
    // A trace names a file by a shorter or a longer path than the repository does.
    let mut fits = files.iter().filter(|(name, _)| name.ends_with(&ending) || path.ends_with(&format!("/{name}")));
    let (name, all) = files.iter().find(|(name, _)| name == path).or_else(|| fits.next().filter(|_| fits.next().is_none())).ok_or("code_file_unknown")?;
    let count = all.lines().count();
    let line = line.min(count.max(1));
    let from = line.saturating_sub(FILE_LINES / 2).max(1);
    let mut lines = vec![format!("{name}, {count} lines, {}", link(name, line))];
    lines.extend(numbered(all, from, from + FILE_LINES - 1, line));
    Ok(Found { total: count, lines, note: String::new() })
}

/// The names that the tag of an image may hold: a commit inside it, the tag itself, and the tag with a v.
fn versions_in(image: &str) -> Vec<String> {
    let image = image.split('@').next().unwrap_or(image);
    let Some(tag) = image.rsplit('/').next().and_then(|last| last.split_once(':')).map(|(_, tag)| tag).or_else(|| (!image.contains('/')).then_some(image)) else {
        // A branch with a slash and no tag.
        return vec![image.to_string()];
    };
    let mut names: Vec<String> = tag.split(['-', '_', '.', '+']).filter(|part| (7..=40).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_hexdigit()) && part.bytes().any(|b| b.is_ascii_alphabetic())).map(String::from).collect();
    names.push(tag.to_string());
    if tag.starts_with(|c: char| c.is_ascii_digit()) && tag.contains('.') {
        names.push(format!("v{tag}"));
    }
    names.dedup();
    names
}

struct Commit {
    id: String,
    at: String,
    who: String,
    what: String,
}

impl Commit {
    fn line(&self) -> String {
        let first = self.what.lines().next().unwrap_or("");
        format!("{} {} {}: {}", self.at, short(&self.id), safe(&self.who), safe(first))
    }
}

impl Reader<'_> {
    /// The address of a line for a person.
    fn link(&self, commit: &str, path: &str, line: usize) -> String {
        let path = path.split('/').map(escaped).collect::<Vec<_>>().join("/");
        let (site, name) = (self.site(), &self.place.repository);
        match self.place.service {
            Service::GitHub => format!("{site}/{name}/blob/{commit}/{path}#L{line}"),
            Service::GitLab => format!("{site}/{name}/-/blob/{commit}/{path}#L{line}"),
            Service::AzureDevOps => format!("{site}{}?path=/{path}&version=GC{commit}&line={line}&lineEnd={line}&lineStartColumn=1&lineEndColumn=200", self.devops_page()),
        }
    }

    fn compare_link(&self, from: &str, to: &str) -> String {
        let (site, name) = (self.site(), &self.place.repository);
        match self.place.service {
            Service::GitHub => format!("{site}/{name}/compare/{from}...{to}"),
            Service::GitLab => format!("{site}/{name}/-/compare/{from}...{to}"),
            Service::AzureDevOps => format!("{site}{}/branchCompare?baseVersion=GC{from}&targetVersion=GC{to}", self.devops_page()),
        }
    }

    fn devops_page(&self) -> String {
        let parts: Vec<String> = self.place.repository.split('/').map(escaped).collect();
        format!("/{}/{}/_git/{}", parts[0], parts[1], parts[2])
    }

    /// The path of the project, which owns the builds and the work items.
    pub(super) fn devops_project(&self) -> String {
        let parts: Vec<String> = self.place.repository.split('/').map(escaped).collect();
        format!("/{}/{}", parts[0], parts[1])
    }

    fn site(&self) -> String {
        match self.place.service {
            Service::GitHub if self.base == "https://api.github.com" => String::from("https://github.com"),
            Service::GitHub => self.base.trim_end_matches("/api/v3").to_string(),
            Service::GitLab => self.base.trim_end_matches("/api/v4").to_string(),
            Service::AzureDevOps => self.base.clone(),
        }
    }

    /// The text files of one version, from memory or from the archive that the service makes of it.
    async fn files(&self, commit: &str) -> Result<(Files, usize), &'static str> {
        let name = format!("{}/{}@{commit}", self.base, self.place.repository);
        if let Some(kept) = KEPT.lock().ok().and_then(|kept| kept.as_ref().filter(|one| one.name == name).map(|one| (one.files.clone(), one.left_out))) {
            return Ok(kept);
        }
        let root = self.root();
        let path = match self.place.service {
            Service::GitHub => format!("{root}/zipball/{commit}"),
            Service::GitLab => format!("{root}/repository/archive.zip?sha={commit}"),
            Service::AzureDevOps => format!("{root}/items?scopePath=/&recursionLevel=Full&download=true&$format=zip&versionDescriptor.version={commit}&versionDescriptor.versionType=commit&api-version=7.1"),
        };
        let accept = if self.place.service == Service::AzureDevOps { "application/zip" } else { "*/*" };
        let first = self.get_at(&format!("{}{path}", self.base), self.token, accept, MAX_ARCHIVE_BYTES, DOWNLOAD_TIME).await;
        let archive = match first {
            Err(Stop::Moved(to)) if self.may_follow(&to) => self.get_at(&to, None, accept, MAX_ARCHIVE_BYTES, DOWNLOAD_TIME).await,
            other => other,
        };
        let archive = archive.map_err(|stop| match stop {
            Stop::Because(code) => code,
            Stop::TooLarge => "repository_too_large",
            Stop::Moved(_) => "repository_moved",
        })?;
        let top_folder = self.place.service != Service::AzureDevOps;
        let (files, left_out) = tokio::task::spawn_blocking(move || opened(archive, top_folder)).await.map_err(|_| "repository_answer_unreadable")??;
        let files = Arc::new(files);
        if let Ok(mut kept) = KEPT.lock() {
            *kept = Some(Kept { name, files: files.clone(), left_out, at: Instant::now() });
        }
        tokio::spawn(async {
            tokio::time::sleep(KEEP).await;
            // fdai-ignore: fdai-ql/rust-mutex-toctou reason=the age is read and the files are dropped under this one lock
            if let Ok(mut kept) = KEPT.lock() {
                if kept.as_ref().is_some_and(|one| one.at.elapsed() >= KEEP) {
                    *kept = None;
                }
            }
        });
        Ok((files, left_out))
    }

    /// GitHub hands the archive out at a second address of its own.
    fn may_follow(&self, to: &str) -> bool {
        let host = |address: &str| address.split_once("://").map_or("", |(_, rest)| rest.split('/').next().unwrap_or("")).to_ascii_lowercase();
        let (own, other) = (host(&self.base), host(to));
        let codeload = format!("codeload.{}", own.trim_start_matches("api."));
        self.place.service == Service::GitHub && !other.is_empty() && (other == own || to.starts_with("https://") && other == codeload)
    }

    async fn version(&self, asked: &str) -> Result<String, &'static str> {
        for name in versions_in(asked) {
            match self.place.service {
                Service::AzureDevOps => {
                    let root = self.root();
                    let is_id = name.bytes().all(|b| b.is_ascii_hexdigit());
                    if is_id && name.len() == 40 {
                        return Ok(name);
                    }
                    for kind in ["tag", "branch"] {
                        let query = format!("searchCriteria.itemVersion.version={}&searchCriteria.itemVersion.versionType={kind}&searchCriteria.$top=1&api-version=7.1", escaped(&name));
                        if let Some(id) = self.json(&format!("{root}/commits?{query}")).await.ok().and_then(|found| found["value"][0]["commitId"].as_str().map(String::from)) {
                            return Ok(id);
                        }
                    }
                    if is_id && name.len() >= 7 {
                        // Azure DevOps finds no commit by its short name.
                        let recent = self.json(&format!("{root}/commits?searchCriteria.$top=500&api-version=7.1")).await?;
                        if let Some(id) = recent["value"].as_array().into_iter().flatten().filter_map(|one| one["commitId"].as_str()).find(|id| id.starts_with(&name.to_ascii_lowercase())) {
                            return Ok(id.to_string());
                        }
                    }
                }
                _ => match self.commit_of(&name).await {
                    Ok(id) => return Ok(id),
                    Err("repository_not_found" | "repository_branch_unknown") => {}
                    Err(code) => return Err(code),
                },
            }
        }
        Err("code_version_unknown")
    }

    async fn changes(&self, asked: &Value) -> Result<Found, &'static str> {
        let (from, to) = (text(asked, "from"), text(asked, "to"));
        let mut found = Found::default();
        if !from.is_empty() {
            let (old, new) = (self.version(from).await?, self.version(to).await?);
            found.lines.push(format!("{}: from {} ({from}) to {} ({to}), {}", self.place.repository, short(&old), short(&new), self.compare_link(&old, &new)));
            if old == new {
                found.lines.push(String::from("Both are the same version, so the code did not change"));
                return Ok(found);
            }
            let (commits, files) = self.compared(&old, &new).await?;
            if commits.is_empty() {
                // Going back is a release too.
                let (back, _) = self.compared(&new, &old).await?;
                if !back.is_empty() {
                    found.lines.push(format!("THIS RELEASE WENT BACK: it took these {} commits out again", back.len()));
                }
                found.total = back.len();
                found.lines.extend(back.iter().take(MAX_COMMITS).map(Commit::line));
                return Ok(found);
            }
            found.total = commits.len();
            found.lines.push(format!("{} commits, the newest first:", commits.len()));
            found.lines.extend(commits.iter().take(MAX_COMMITS).map(Commit::line));
            found.lines.push(format!("{} changed files:", files.len()));
            found.lines.extend(files.iter().take(MAX_CHANGED).cloned());
            if commits.len() > MAX_COMMITS || files.len() > MAX_CHANGED {
                found.note = String::from("only the first commits and files are listed, the link shows all of them");
            }
            return Ok(found);
        }
        let start = if to.is_empty() { self.branch().await? } else { self.version(to).await? };
        let span = text(asked, "before");
        let until = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(span);
        let hours = i64::try_from(asked["hours"].as_u64().unwrap_or(72)).unwrap_or(72);
        let moments = until.map(|until| (iso_of(until - hours * 3600), iso_of(until)));
        let commits = self.last_commits(&start, !to.is_empty(), moments.as_ref(), text(asked, "path")).await?;
        found.total = commits.len();
        found.lines.push(match &moments {
            Some((since, until)) => format!("{}: {} commits from {since} to {until}. That they came before the release does not prove that it holds them", self.place.repository, commits.len()),
            None => format!("{}: the last {} commits up to {}", self.place.repository, commits.len(), short(&start)),
        });
        let files = futures_util::future::join_all(commits.iter().take(COMMITS_WITH_FILES).map(|one| self.files_of_commit(&one.id))).await;
        let mut files = files.into_iter();
        for one in &commits {
            found.lines.push(one.line());
            if let Some(Ok(files)) = files.next() {
                found.lines.extend(files.iter().take(12).map(|file| format!("    {file}")));
                if files.len() > 12 {
                    found.lines.push(format!("    and {} more files", files.len() - 12));
                }
            }
        }
        Ok(found)
    }

    fn commits_of(&self, rows: &Value) -> Vec<Commit> {
        rows.as_array().into_iter().flatten().map(|one| {
            let (id, at, who, what) = match self.place.service {
                Service::GitHub => (&one["sha"], &one["commit"]["committer"]["date"], &one["commit"]["author"]["name"], &one["commit"]["message"]),
                Service::GitLab => (&one["id"], &one["committed_date"], &one["author_name"], &one["title"]),
                Service::AzureDevOps => (&one["commitId"], &one["committer"]["date"], &one["author"]["name"], &one["comment"]),
            };
            let plain = |value: &Value| value.as_str().unwrap_or("").to_string();
            Commit { id: plain(id), at: plain(at), who: plain(who), what: plain(what) }
        }).collect()
    }

    fn files_in(&self, rows: &Value) -> Vec<String> {
        rows.as_array().into_iter().flatten().filter_map(|one| {
            let (path, how) = match self.place.service {
                Service::GitHub => (one["filename"].as_str()?, format!("{} +{} -{}", text(one, "status"), one["additions"], one["deletions"])),
                Service::GitLab => {
                    let how = if one["new_file"] == true { "added" } else if one["deleted_file"] == true { "removed" } else { "modified" };
                    let count = |sign: char| text(one, "diff").lines().filter(|line| line.starts_with(sign)).count();
                    (one["new_path"].as_str()?, format!("{how} +{} -{}", count('+'), count('-')))
                }
                Service::AzureDevOps if one["item"]["isFolder"] == true => return None,
                Service::AzureDevOps => (one["item"]["path"].as_str()?.trim_start_matches('/'), text(one, "changeType").to_string()),
            };
            Some(format!("{} ({how})", safe(path)))
        }).collect()
    }

    async fn compared(&self, from: &str, to: &str) -> Result<(Vec<Commit>, Vec<String>), &'static str> {
        let root = self.root();
        Ok(match self.place.service {
            Service::GitHub => {
                let all = self.json(&format!("{root}/compare/{from}...{to}")).await?;
                let mut commits = self.commits_of(&all["commits"]);
                commits.reverse();
                (commits, self.files_in(&all["files"]))
            }
            Service::GitLab => {
                let all = self.json(&format!("{root}/repository/compare?from={from}&to={to}")).await?;
                let mut commits = self.commits_of(&all["commits"]);
                commits.sort_by(|a, b| b.at.cmp(&a.at));
                (commits, self.files_in(&all["diffs"]))
            }
            Service::AzureDevOps => {
                let commits = format!("{root}/commits?searchCriteria.itemVersion.version={from}&searchCriteria.itemVersion.versionType=commit&searchCriteria.compareVersion.version={to}&searchCriteria.compareVersion.versionType=commit&searchCriteria.$top=100&api-version=7.1");
                let files = format!("{root}/diffs/commits?baseVersion={from}&baseVersionType=commit&targetVersion={to}&targetVersionType=commit&$top=200&api-version=7.1");
                let (commits, files) = (self.json(&commits).await?, self.json(&files).await?);
                (self.commits_of(&commits["value"]), self.files_in(&files["changes"]))
            }
        })
    }

    async fn last_commits(&self, start: &str, is_commit: bool, moments: Option<&(String, String)>, path: &str) -> Result<Vec<Commit>, &'static str> {
        let (root, start, most) = (self.root(), escaped(start), if moments.is_some() { MAX_COMMITS } else { 10 });
        let span = |since: &str, until: &str| moments.map(|(a, b)| format!("&{since}={}&{until}={}", escaped(a), escaped(b))).unwrap_or_default();
        let only = |key: &str| if path.is_empty() { String::new() } else { format!("&{key}={}", escaped(path)) };
        Ok(match self.place.service {
            Service::GitHub => self.commits_of(&self.json(&format!("{root}/commits?sha={start}&per_page={most}{}{}", span("since", "until"), only("path"))).await?),
            Service::GitLab => self.commits_of(&self.json(&format!("{root}/repository/commits?ref_name={start}&per_page={most}{}{}", span("since", "until"), only("path"))).await?),
            Service::AzureDevOps => {
                let kind = if is_commit { "commit" } else { "branch" };
                let query = format!("searchCriteria.itemVersion.version={start}&searchCriteria.itemVersion.versionType={kind}&searchCriteria.$top={most}{}{}&api-version=7.1", span("searchCriteria.fromDate", "searchCriteria.toDate"), only("searchCriteria.itemPath"));
                self.commits_of(&self.json(&format!("{root}/commits?{query}")).await?["value"])
            }
        })
    }

    async fn files_of_commit(&self, id: &str) -> Result<Vec<String>, &'static str> {
        let root = self.root();
        Ok(match self.place.service {
            Service::GitHub => self.files_in(&self.json(&format!("{root}/commits/{id}")).await?["files"]),
            Service::GitLab => self.files_in(&self.json(&format!("{root}/repository/commits/{id}/diff")).await?),
            Service::AzureDevOps => self.files_in(&self.json(&format!("{root}/commits/{id}/changes?api-version=7.1")).await?["changes"]),
        })
    }
}

/// One read as the chat takes it, in the form of a result of Core.
pub async fn answer(db: &DbHandle, asked: &Value) -> Value {
    let started = Instant::now();
    let found = read(db, asked).await;
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
    match found {
        Ok(found) => json!({"kind": asked["kind"], "title": asked["title"], "ok": true, "lines": found.lines, "total": found.total, "note": found.note, "ms": ms}),
        Err(why) => json!({"kind": asked["kind"], "title": asked["title"], "ok": false, "error": why, "ms": ms}),
    }
}

#[cfg(test)]
#[path = "code_tests.rs"]
mod tests;
