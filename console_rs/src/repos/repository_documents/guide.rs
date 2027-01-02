// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A first draft of an operating document about a repository: what it is, how it starts, how it is delivered,
//! what it needs, and who owns it. Only what stands in the files is written down, without a model. A person
//! checks it in the editor, fills in what no file says, and saves it. Nothing is stored here.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::{is_side, load, place_of, safe, short, Reader, Service};
use crate::db::DbHandle;
use crate::repos::repository_documents::Refusal;

const MOST: usize = 12;
const MOST_NAMES: usize = 24;
const INTRO_CHARS: usize = 600;

type Said = (&'static str, &'static str);

const LANGUAGES: [(&str, &str); 14] = [
    ("py", "Python"), ("js", "JavaScript"), ("jsx", "JavaScript"), ("mjs", "JavaScript"), ("ts", "TypeScript"), ("tsx", "TypeScript"), ("cs", "C#"), ("java", "Java"),
    ("kt", "Kotlin"), ("go", "Go"), ("rs", "Rust"), ("rb", "Ruby"), ("php", "PHP"), ("ps1", "PowerShell"),
];
/// What a list of dependencies says about the frame of an app.
const FRAMES: [(&str, &str); 15] = [
    ("\"express\"", "Express"), ("\"next\"", "Next.js"), ("\"react\"", "React"), ("\"vue\"", "Vue"), ("@nestjs/core", "NestJS"), ("django", "Django"), ("flask", "Flask"), ("fastapi", "FastAPI"),
    ("spring-boot", "Spring Boot"), ("microsoft.net.sdk.web", "ASP.NET Core"), ("microsoft.azure.functions", "Azure Functions"), ("azure-functions", "Azure Functions"),
    ("gin-gonic/gin", "Gin"), ("axum", "Axum"), ("celery", "Celery"),
];
/// What a list of dependencies says about the services that an app calls.
const CALLS: [(&str, &str); 36] = [
    ("redis", "Redis"), ("ioredis", "Redis"), ("stackexchange.redis", "Redis"), ("go-redis", "Redis"), ("psycopg", "PostgreSQL"), ("asyncpg", "PostgreSQL"), ("npgsql", "PostgreSQL"), ("\"pg\"", "PostgreSQL"), ("postgresql", "PostgreSQL"), ("tokio-postgres", "PostgreSQL"),
    ("mysql", "MySQL"), ("pymysql", "MySQL"), ("pymongo", "MongoDB"), ("mongoose", "MongoDB"), ("mongodb", "MongoDB"), ("go.mongodb.org", "MongoDB"), ("azure-cosmos", "Azure Cosmos DB"), ("microsoft.azure.cosmos", "Azure Cosmos DB"), ("@azure/cosmos", "Azure Cosmos DB"), ("azcosmos", "Azure Cosmos DB"),
    ("microsoft.data.sqlclient", "SQL Server"), ("system.data.sqlclient", "SQL Server"), ("pyodbc", "SQL Server"), ("mssql", "SQL Server"), ("azure-servicebus", "Azure Service Bus"), ("azure.messaging.servicebus", "Azure Service Bus"), ("@azure/service-bus", "Azure Service Bus"), ("azservicebus", "Azure Service Bus"),
    ("azure-eventhub", "Azure Event Hubs"), ("azure.messaging.eventhubs", "Azure Event Hubs"), ("@azure/event-hubs", "Azure Event Hubs"), ("kafka", "Kafka"), ("confluent-kafka", "Kafka"), ("azure-storage", "Azure Storage"), ("azure.storage", "Azure Storage"), ("@azure/storage", "Azure Storage"),
];
/// How code reads a setting. The name follows in quotes, or right after it for `process.env.`.
const SETTINGS: [&str; 9] = ["os.environ[", "os.environ.get(", "os.getenv(", "process.env.", "process.env[", "GetEnvironmentVariable(", "env::var(", "System.getenv(", "os.Getenv("];

/// The draft for one connected repository.
///
/// # Errors
/// Why there is none, as a code that the screen has words for.
pub async fn draft(db: &DbHandle, id: &str, english: bool) -> Result<Value, Refusal> {
    let all = load(db).await?;
    let saved = all.get(id).ok_or((404, "repository_connection_unknown"))?;
    if saved["with_code"] != true {
        return Err((422, "repository_code_off"));
    }
    let place = place_of(saved).map_err(|code| (422, code))?;
    let token = if saved["with_token"] == true { Some(place.service.token().ok_or((422, "repository_token_missing"))?) } else { None };
    let base = place.service.address();
    let reader = Reader { place: &place, base: base.trim_end_matches('/').to_string(), token: token.as_deref() };
    draft_at(&reader, english).await.map_err(|code| (422, code))
}

async fn draft_at(reader: &Reader<'_>, english: bool) -> Result<Value, &'static str> {
    let branch = reader.branch().await?;
    let commit = reader.commit(&branch).await?;
    let (files, left_out) = reader.files(&commit).await?;
    if files.is_empty() {
        return Err("repository_empty");
    }
    let name = reader.place.repository.clone();
    let link = reader.version_link(&commit);
    let (title, text) = tokio::task::spawn_blocking(move || written(&files, &From { name: &name, branch: &branch, commit: &commit, link: &link, day: &crate::domains::chat::now_utc_iso()[..10] }, english))
        .await.map_err(|_| "repository_answer_unreadable")?;
    Ok(json!({ "title": title, "markdown": text, "left_out": left_out }))
}

impl Reader<'_> {
    /// The page of one version of the repository.
    fn version_link(&self, commit: &str) -> String {
        let (site, name) = (self.site(), &self.place.repository);
        match self.place.service {
            Service::GitHub => format!("{site}/{name}/tree/{commit}"),
            Service::GitLab => format!("{site}/{name}/-/tree/{commit}"),
            Service::AzureDevOps => format!("{site}{}?version=GC{commit}", self.devops_page()),
        }
    }
}

struct From<'a> {
    name: &'a str,
    branch: &'a str,
    commit: &'a str,
    link: &'a str,
    day: &'a str,
}

/// The text so far. Each part comes only when the files say something about it.
struct Page {
    english: bool,
    text: String,
}

impl Page {
    fn t(&self, said: Said) -> &'static str {
        if self.english { said.1 } else { said.0 }
    }

    fn part(&mut self, title: Said, lines: Vec<String>) {
        if lines.is_empty() {
            return;
        }
        self.text += &format!("\n## {}\n", self.t(title));
        let left = lines.len().saturating_sub(MOST);
        for line in lines.iter().take(MOST) {
            self.text += &format!("- {line}\n");
        }
        if left > 0 {
            self.text += &if self.english { format!("- {left} more\n") } else { format!("- 그 밖에 {left}개\n") };
        }
    }
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase()
}

/// One line of a file as it may stand in the document. An arrow would become a rule of cause and effect there.
fn shown(line: &str) -> String {
    safe(line.trim()).replace("->", ",").replace("=>", ",").replace('→', ",").replace('`', "'")
}

fn quoted(line: &str) -> String {
    format!("`{}`", shown(line))
}

fn written(files: &[(String, String)], from: &From, english: bool) -> (String, String) {
    let mut own: Vec<&(String, String)> = files.iter().filter(|(path, _)| !is_side(path)).collect();
    // What stands at the top of the repository is about all of it.
    own.sort_by_key(|(path, _)| (path.matches('/').count(), path.as_str()));
    let readme = files.iter().filter(|(path, _)| file_name(path).starts_with("readme")).min_by_key(|(path, _)| path.matches('/').count());
    let short_name = from.name.rsplit('/').next().unwrap_or(from.name);
    let title = if english { format!("{short_name} repository guide") } else { format!("{short_name} 저장소 안내") };
    let mut page = Page { english, text: format!("# {title}\n") };
    page.text += &if english {
        format!("> Read on {} from branch {} of {} (commit {}). This document does not change by itself when the repository does.\n", from.day, from.branch, from.name, short(from.commit))
    } else {
        format!("> {}에 {} 저장소의 {} 브랜치(커밋 {})에서 읽은 내용입니다. 저장소가 바뀌어도 이 문서는 저절로 바뀌지 않습니다.\n", from.day, from.name, from.branch, short(from.commit))
    };
    let intro = readme.map(|(_, text)| intro_of(text)).unwrap_or_default();
    if !intro.is_empty() {
        page.text += &format!("\n## {}\n{}\n", page.t(("하는 일", "What it does")), intro.join("\n"));
    }
    page.part(("구성", "What it is made of"), made_of(&own, english));
    page.part(("실행", "How it starts"), starts(&own, english));
    page.part(("배포", "How it is delivered"), delivery(&own, english));
    page.part(("쓰는 Azure 리소스", "Azure resources in its code"), azure(&own, english));
    page.part(("필요한 설정값", "Settings it reads"), settings(&own, english));
    page.part(("상태 확인 주소", "Health checks"), health(&own, english));
    page.part(("담당", "Owners"), owners(files));
    let ask: [Said; 3] = [
        ("장애가 났을 때 연락할 사람이나 팀:", "Who to call when it fails:"),
        ("다시 시작하는 방법과 이전 버전으로 되돌리는 방법:", "How to restart it, and how to go back to the last version:"),
        ("자주 생기는 장애와 먼저 볼 것:", "Faults that come back, and what to look at first:"),
    ];
    page.text += &format!("\n## {}\n", page.t(("저장소에 없어 사람이 채울 내용", "To be filled in by a person")));
    for one in ask {
        page.text += &format!("- [ ] {}\n", page.t(one));
    }
    page.text += &format!("\n## {}\n- {}\n", page.t(("출처", "Source")), from.link);
    (title, page.text)
}

/// The first sentences of a README, without badges, pictures, lists and code. A head of names and values comes
/// before the text in some of them.
fn intro_of(text: &str) -> Vec<String> {
    let text = text.trim_start().strip_prefix("---\n").and_then(|rest| rest.split_once("\n---")).map_or(text, |(_, rest)| rest);
    let (mut out, mut chars, mut in_code, mut in_comment): (Vec<String>, usize, bool, bool) = (Vec::new(), 0, false, false);
    for raw in text.lines().take(200) {
        let line = raw.trim();
        in_comment |= line.starts_with("<!--");
        if in_comment {
            in_comment = !line.contains("-->");
            continue;
        }
        if line.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if line.starts_with('#') && !out.is_empty() {
            break;
        }
        let no_sentence = in_code || line.is_empty() || ["#", "!", "[!", "[![", "<", ">", "|", "-", "*", "=", "1."].iter().any(|start| line.starts_with(start));
        if no_sentence {
            continue;
        }
        // A long line is cut, so its sentences stand alone.
        let line = without_links(line).split_inclusive(". ").map(shown).collect::<Vec<_>>().join(" ");
        chars += line.chars().count();
        out.push(line);
        if chars >= INTRO_CHARS || out.len() >= 8 {
            break;
        }
    }
    out
}

/// `[name](address)` becomes `name`.
fn without_links(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(at) = rest.find("](") {
        let (before, after) = rest.split_at(at);
        let Some(end) = after.find(')') else { break };
        match before.rfind('[') {
            Some(open) => out += &format!("{}{}", &before[..open], &before[open + 1..]),
            None => out += before,
        }
        rest = &after[end + 1..];
    }
    out + rest
}

fn is_dependencies(path: &str) -> bool {
    let name = file_name(path);
    matches!(name.as_str(), "package.json" | "pyproject.toml" | "pipfile" | "go.mod" | "cargo.toml" | "pom.xml" | "gemfile" | "composer.json" | "directory.packages.props")
        || name.starts_with("requirements") && name.ends_with(".txt") || name.ends_with(".csproj") || name.starts_with("build.gradle")
}

/// Whether a list names a package that starts with this. `instrumentation-django` is not Django.
fn names(list: &str, word: &str) -> bool {
    list.lines().map(|line| line.split(" #").next().unwrap_or(line)).filter(|line| !line.trim_start().starts_with('#'))
        .any(|line| line.match_indices(word).any(|(at, _)| !line[..at].ends_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))))
}

/// The known names that the lists of dependencies hold, each once.
fn named_in(files: &[&(String, String)], known: &[(&str, &'static str)]) -> Vec<&'static str> {
    let lists: Vec<String> = files.iter().filter(|(path, _)| is_dependencies(path)).map(|(_, text)| text.to_lowercase()).collect();
    let found: BTreeSet<&str> = known.iter().filter(|(word, _)| lists.iter().any(|list| names(list, word))).map(|(_, name)| *name).collect();
    found.into_iter().collect()
}

fn made_of(files: &[&(String, String)], english: bool) -> Vec<String> {
    let t = |ko: &str, en: &str| if english { en.to_string() } else { ko.to_string() };
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (path, _) in files {
        let end = path.rsplit_once('.').map_or("", |(_, end)| end);
        if let Some((_, name)) = LANGUAGES.iter().find(|(known, _)| *known == end) {
            *counts.entry(name).or_default() += 1;
        }
    }
    let mut counts: Vec<(&str, usize)> = counts.into_iter().collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let mut out = Vec::new();
    if !counts.is_empty() {
        let all: Vec<String> = counts.iter().take(4).map(|(name, count)| if english { format!("{name} ({count} files)") } else { format!("{name} (파일 {count}개)") }).collect();
        out.push(format!("{}: {}", t("언어", "Languages"), all.join(", ")));
    }
    for (label, known) in [(t("프레임워크", "Frameworks"), &FRAMES[..]), (t("연결하는 데이터베이스와 서비스", "Databases and services it calls"), &CALLS[..])] {
        let found = named_in(files, known);
        if !found.is_empty() {
            out.push(format!("{label}: {}", found.join(", ")));
        }
    }
    out
}

/// What follows a word at the start of a line, such as `EXPOSE 8080`.
fn after<'a>(text: &'a str, word: &str) -> Vec<&'a str> {
    text.lines().filter_map(|line| line.trim().split_once(' ').filter(|(first, _)| first.eq_ignore_ascii_case(word)).map(|(_, rest)| rest.trim())).collect()
}

fn starts(files: &[&(String, String)], english: bool) -> Vec<String> {
    let t = |ko: &str, en: &str| if english { en.to_string() } else { ko.to_string() };
    let mut out = Vec::new();
    for (path, text) in files {
        let name = file_name(path);
        if name.starts_with("dockerfile") || name.ends_with(".dockerfile") {
            let mut facts = Vec::new();
            facts.extend(after(text, "FROM").last().map(|image| format!("{} {}", t("기본 이미지", "base image"), quoted(image.split_whitespace().find(|part| !part.starts_with("--")).unwrap_or(image)))));
            let ports = after(text, "EXPOSE").join(" ");
            if !ports.is_empty() {
                facts.push(format!("{} {}", t("포트", "port"), shown(&ports)));
            }
            facts.extend(after(text, "ENTRYPOINT").last().or(after(text, "CMD").last()).map(|command| format!("{} {}", t("시작 명령", "start command"), quoted(command))));
            out.push(format!("{}: {}", quoted(path), facts.join(", ")));
        } else if (name.starts_with("docker-compose") || name.starts_with("compose")) && (name.ends_with(".yml") || name.ends_with(".yaml")) {
            let services: Vec<&str> = text.lines().skip_while(|line| line.trim_end() != "services:").skip(1).take_while(|line| line.is_empty() || line.starts_with([' ', '#']))
                .filter_map(|line| line.strip_prefix("  ").filter(|line| !line.starts_with([' ', '#', '-'])).and_then(|line| line.trim_end().strip_suffix(':'))).collect();
            if !services.is_empty() {
                out.push(format!("{}: {} {}", quoted(path), t("함께 뜨는 것", "starts"), shown(&services.join(", "))));
            }
        } else if name == "package.json" {
            let scripts = serde_json::from_str::<Value>(text).unwrap_or(Value::Null)["scripts"].take();
            let known: Vec<String> = ["start", "build", "test"].iter().filter_map(|key| Some(format!("{key} {}", quoted(scripts[*key].as_str()?)))).collect();
            if !known.is_empty() {
                out.push(format!("{}: {}", quoted(path), known.join(", ")));
            }
        }
    }
    out
}

fn delivery(files: &[&(String, String)], english: bool) -> Vec<String> {
    let top = |text: &str, key: &str| text.lines().find_map(|line| line.strip_prefix(key).map(|rest| shown(rest.trim().trim_matches(['"', '\'']))).filter(|found| !found.is_empty()));
    // One line for each way of delivery, with the names that belong to it.
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (path, text) in files {
        let (lower, name) = (path.to_ascii_lowercase(), file_name(path));
        let yaml = name.ends_with(".yml") || name.ends_with(".yaml");
        let service = if lower.starts_with(".github/workflows/") && yaml { "GitHub Actions" }
            else if name.starts_with("azure-pipelines") && yaml || lower.starts_with(".azure-pipelines/") || lower.starts_with(".azuredevops/") && yaml { "Azure Pipelines" }
            else if name == ".gitlab-ci.yml" { "GitLab CI" } else if name == "jenkinsfile" { "Jenkins" } else if name == "chart.yaml" { "Helm" } else if name == "azure.yaml" { "Azure Developer CLI" } else { "" };
        if !service.is_empty() {
            found.entry(service.into()).or_default().insert(top(text, "name:").unwrap_or_else(|| shown(path)));
        } else if yaml && text.contains("apiVersion:") {
            for one in text.split("\n---") {
                let Some(kind) = top(one, "kind:").filter(|kind| ["Deployment", "StatefulSet", "DaemonSet", "CronJob", "Job", "Ingress", "HTTPRoute"].contains(&kind.as_str())) else { continue };
                let called = one.lines().skip_while(|line| line.trim_end() != "metadata:").find_map(|line| line.trim().strip_prefix("name:")).map(shown);
                if let Some(called) = called.filter(|name| !name.is_empty() && !name.contains("{{")) {
                    found.entry(format!("Kubernetes {kind}")).or_default().insert(called);
                }
            }
        }
    }
    found.into_iter().map(|(what, names)| {
        let (left, names) = (names.len().saturating_sub(MOST), names.into_iter().take(MOST).collect::<Vec<_>>().join(", "));
        format!("{what}: {names}{}", and_more(left, english))
    }).collect()
}

fn and_more(left: usize, english: bool) -> String {
    if left == 0 { String::new() } else if english { format!(" and {left} more") } else { format!(" 그 밖에 {left}개") }
}

/// The kinds of Azure resources that Bicep and Terraform files make. Rights and parts of a resource are left out.
fn azure(files: &[&(String, String)], english: bool) -> Vec<String> {
    let mut found: BTreeMap<String, (usize, &str)> = BTreeMap::new();
    for (path, text) in files {
        let lines = text.lines().map(str::trim).filter(|line| line.starts_with("resource "));
        let kinds: Vec<&str> = if path.ends_with(".bicep") {
            lines.filter_map(|line| line.split('\'').nth(1)?.split('@').next()).filter(|kind| kind.contains('/')).collect()
        } else if path.ends_with(".tf") {
            lines.filter_map(|line| line.split('"').nth(1)).filter(|kind| kind.starts_with("azurerm_") || kind.starts_with("azapi_")).collect()
        } else {
            continue;
        };
        for kind in kinds.into_iter().filter(|kind| kind.matches('/').count() < 2 && !["Microsoft.Authorization/", "Microsoft.Graph/", "_role_", "ssociation"].iter().any(|part| kind.contains(part))) {
            found.entry(shown(kind)).or_insert((0, path)).0 += 1;
        }
    }
    found.into_iter().map(|(kind, (count, path))| {
        let count = if count < 2 { String::new() } else if english { format!(", {count} times") } else { format!(" {count}개") };
        format!("`{kind}`{count} ({})", shown(path))
    }).collect()
}

/// Names of settings only. Their values are not in the code, and a value that is there is never shown.
fn settings(files: &[&(String, String)], english: bool) -> Vec<String> {
    let mut names: BTreeSet<&str> = BTreeSet::new();
    let name_at = |rest: &'_ str| rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
    for (path, text) in files {
        for start in SETTINGS {
            for (at, _) in text.match_indices(start) {
                let rest = text[at + start.len()..].trim_start_matches(['"', '\'']);
                names.insert(&rest[..name_at(rest)]);
            }
        }
        if path.ends_with(".yml") || path.ends_with(".yaml") {
            let listed = text.lines().filter_map(|line| line.trim().strip_prefix("- name:")).map(|name| name.trim().trim_matches(['"', '\'']));
            names.extend(listed.filter(|name| name.contains('_') && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')));
        }
    }
    let usual = ["PATH", "HOME", "PORT", "NODE_ENV", "CI"];
    let names: Vec<&str> = names.into_iter().filter(|name| (3..=60).contains(&name.len()) && !usual.contains(name) && !name.as_bytes()[0].is_ascii_digit()).collect();
    if names.is_empty() {
        return Vec::new();
    }
    let left = names.len().saturating_sub(MOST_NAMES);
    let shown: Vec<String> = names.iter().take(MOST_NAMES).map(|name| format!("`{name}`")).collect();
    vec![format!("{}{}", shown.join(", "), and_more(left, english))]
}

fn health(files: &[&(String, String)], english: bool) -> Vec<String> {
    let mut found: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for (path, text) in files.iter().filter(|(path, _)| path.ends_with(".yml") || path.ends_with(".yaml")) {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for (at, _) in lines.iter().enumerate().filter(|(_, line)| **line == "httpGet:") {
            let asked = lines[at + 1..].iter().take(4).find_map(|line| line.strip_prefix("path:")).map(|path| path.trim().trim_matches(['"', '\'']));
            if let Some(asked) = asked.filter(|asked| asked.starts_with('/')) {
                found.entry(quoted(asked)).or_default().insert(path);
            }
        }
    }
    found.into_iter().map(|(asked, paths)| {
        let (first, more) = (paths.iter().min_by_key(|path| path.len()).copied().unwrap_or_default(), paths.len() - 1);
        format!("{asked} ({}{})", shown(first), and_more(more, english))
    }).collect()
}

/// The teams and accounts of a CODEOWNERS file. Mail addresses are left out.
fn owners(files: &[(String, String)]) -> Vec<String> {
    let found = files.iter().find(|(path, _)| file_name(path) == "codeowners");
    let lines = found.into_iter().flat_map(|(_, text)| text.lines()).map(str::trim).filter(|line| !line.is_empty() && !line.starts_with(['#', '[']));
    lines.filter_map(|line| {
        let mut parts = line.split_whitespace();
        let what = parts.next()?;
        let who: Vec<String> = parts.filter(|who| who.starts_with('@')).map(shown).collect();
        (!who.is_empty()).then(|| format!("{}: {}", quoted(what), who.join(", ")))
    }).collect()
}

#[cfg(test)]
#[path = "guide_tests.rs"]
mod tests;
