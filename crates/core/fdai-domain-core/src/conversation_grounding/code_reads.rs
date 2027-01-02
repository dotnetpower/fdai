// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads of the code of the repositories that an owner connected. The model proposes them next to the reads
//! of Azure. They are checked here, and the Console carries them out, which alone holds the connections.

use serde_json::{json, Value};

pub const MAX_REPOSITORIES: usize = 12;
const KINDS: [&str; 4] = ["code_search", "code_file", "code_changes", "code_runs"];
const MAX_TEXT: usize = 300;

/// A connected repository: its full name, such as `owner/shop`, and the branch that is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeRepository {
    pub name: String,
    pub branch: String,
}

impl CodeRepository {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({"name": self.name, "branch": self.branch})
    }

    #[must_use]
    pub fn list_from_json(list: &Value) -> Vec<Self> {
        let plain = |one: &Value, key: &str| one[key].as_str().unwrap_or("").chars().filter(|c| !c.is_control() && !"<>".contains(*c)).take(400).collect::<String>();
        list.as_array().into_iter().flatten().take(MAX_REPOSITORIES).map(|one| Self { name: plain(one, "name"), branch: plain(one, "branch") }).filter(|one| !one.name.is_empty()).collect()
    }
}

#[must_use]
pub fn is_code_read(read: &Value) -> bool {
    read["kind"].as_str().is_some_and(|kind| KINDS.contains(&kind))
}

/// The short name is enough when it fits to one repository.
fn repository_of(read: &Value, known: &[CodeRepository]) -> Result<String, String> {
    let asked = read["repository"].as_str().unwrap_or("").trim().trim_matches('/').to_lowercase();
    let fits: Vec<&CodeRepository> = known.iter().filter(|one| {
        let name = one.name.to_lowercase();
        name == asked || (!asked.is_empty() && name.ends_with(&format!("/{asked}")))
    }).collect();
    match (fits.as_slice(), known) {
        ([one], _) => Ok(one.name.clone()),
        ([], [only]) if asked.is_empty() => Ok(only.name.clone()),
        _ => Err(format!("repository must be one of: {}", known.iter().map(|one| one.name.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

fn path_of(read: &Value) -> Result<String, String> {
    let path = read["path"].as_str().unwrap_or("").trim().trim_matches('/');
    let fine = path.len() <= 400 && !path.contains('\\') && path.split('/').all(|part| !matches!(part, "." | "..")) && !path.chars().any(char::is_control);
    if fine { Ok(path.to_string()) } else { Err(String::from("path must be a path inside the repository")) }
}

/// A commit, tag or branch, or the image of a container, whose tag may name one.
fn version_of(read: &Value, key: &str) -> Result<String, String> {
    let version = read[key].as_str().unwrap_or("").trim();
    let fine = version.len() <= 300 && !version.contains("..") && version.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@+".contains(c));
    if fine { Ok(version.to_string()) } else { Err(format!("{key} must be a commit, a tag, a branch or a container image")) }
}

/// The full time at which a span ends. Empty stands for now.
fn before_of(read: &Value) -> Result<&str, String> {
    let before = read["before"].as_str().unwrap_or("").trim();
    if before.is_empty() || crate::anti_hallucination::parse_rfc3339_epoch_secs(before).is_some() {
        return Ok(before);
    }
    Err(String::from("before must be a full time with its zone, such as 2026-12-28T10:00:00+09:00"))
}

/// # Errors
/// The reason for the model when the read is not allowed or not complete.
pub fn checked_code_read(read: &Value, known: &[CodeRepository]) -> Result<Value, String> {
    let kind = read["kind"].as_str().filter(|kind| KINDS.contains(kind)).ok_or("this is no read of code")?;
    if known.is_empty() {
        return Err(String::from("no code repository is connected"));
    }
    let (repository, path) = (repository_of(read, known)?, path_of(read)?);
    let title = read["title"].as_str().unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(120).collect::<String>();
    let title = if title.is_empty() { repository.clone() } else { title };
    let mut out = json!({"kind": kind, "title": title, "repository": repository, "path": path});
    match kind {
        "code_search" => {
            let text = read["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXT).collect::<String>();
            if text.chars().count() < 3 {
                return Err(String::from("text must hold at least 3 characters that stand in the code"));
            }
            out["text"] = json!(text);
        }
        "code_file" => {
            if path.is_empty() {
                return Err(String::from("path of the file is required"));
            }
            out["line"] = json!(read["line"].as_u64().unwrap_or(1).clamp(1, 1_000_000));
        }
        "code_runs" => {
            let hours = read["hours"].as_u64().unwrap_or(0).min(14 * 24);
            out["hours"] = json!(if hours == 0 { 24 } else { hours });
            out["before"] = json!(before_of(read)?);
        }
        _ => {
            let (from, to) = (version_of(read, "from")?, version_of(read, "to")?);
            let hours = read["hours"].as_u64().unwrap_or(0).min(30 * 24);
            let before = before_of(read)?;
            if to.is_empty() && !from.is_empty() {
                return Err(String::from("from needs to: the version that runs now"));
            }
            out["from"] = json!(from);
            out["to"] = json!(to);
            out["hours"] = json!(if hours == 0 { 72 } else { hours });
            out["before"] = json!(before);
        }
    }
    Ok(out)
}

/// A line of code without the secret that somebody wrote into it. The name stays, so that the finding is still seen.
#[must_use]
pub fn without_written_secret(line: &str) -> String {
    const HIDDEN: &str = "(hidden)";
    // `password = "x"`, `"apiKey": "x"`, `TOKEN: 'x'`, `os.getenv("TOKEN", "x")`
    let (mut out, mut rest, mut secret) = (String::with_capacity(line.len()), line, false);
    while let Some(at) = rest.find(['"', '\'', '`']) {
        let (before, quoted) = rest.split_at(at);
        secret |= before.split(|c: char| !c.is_ascii_alphanumeric() && !"_-".contains(c)).any(super::azure_reads::names_a_secret);
        let mark = quoted.chars().next().unwrap_or('"');
        let Some(end) = quoted[1..].find(mark).map(|end| end + 1) else { break };
        let value = &quoted[1..end];
        // After `password =` only the name of a setting (`DB_PASSWORD`, `config["password"]`) is a name and not the value.
        let can_be_name = !secret || before.trim_end().ends_with('[') || !value.chars().any(|c| c.is_ascii_lowercase());
        let is_name = can_be_name && super::azure_reads::names_a_secret(value) && value.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c));
        out.push_str(before);
        if secret && !is_name && value.chars().count() >= 4 && !value.contains(' ') && !value.contains("${") {
            out.push_str(&format!("{mark}{HIDDEN}{mark}"));
            secret = false;
        } else {
            out.push_str(&quoted[..=end]);
            secret |= is_name;
        }
        rest = &quoted[end + 1..];
    }
    out.push_str(rest);
    let bare = out.split_once(['=', ':']).filter(|(name, value)| {
        let value = value.trim();
        !name.trim().contains(' ') && super::azure_reads::names_a_secret(name.trim()) && value.len() >= 6 && value.chars().all(|c| c.is_ascii_alphanumeric() || "+/=_-.".contains(c)) && value.chars().any(|c| c.is_ascii_digit())
    });
    if let Some((name, _)) = bare {
        return format!("{name}= {HIDDEN}");
    }
    if super::azure_reads::holds_a_secret(&out) { format!("{HIDDEN} a line with a secret") } else { out }
}

/// What the model has to know about the repositories. Empty without one, so that it costs nothing.
#[must_use]
pub fn code_prompt(known: &[CodeRepository]) -> String {
    if known.is_empty() {
        return String::new();
    }
    let list: Vec<String> = known.iter().map(|one| format!("- {} (branch {})", one.name, one.branch)).collect();
    format!("connected code repositories, which can be read next to Azure:\n{}\n{HOW}", list.join("\n"))
}

const HOW: &str = r#"Four more kinds of reads exist for them. Each takes "repository" (one name of the list) and a "title":
- code_search: where a text stands in the code. "text": the fixed part of an error message, a name of a function, a setting, a table or an address, without the values that change, and optional "path" (only below this folder). Take it when an exception, an error message or an unknown setting was found, to name the file and line that causes it, and for every question about the code.
- code_file: the lines around one place. "path" and "line". Take it after a search, to see why the code does that.
- code_changes: the commits and changed files between two versions. "to": what runs now, and "from": what ran before. Each is a commit, a tag, or the complete image of the container as releases shows it. Without "from" it shows the last changes up to "to". When an image names no version, leave both out and give "before" (the time of the release as a full time with its zone) and "hours" (how far back), which shows the commits before it. Take it after releases showed that the errors began with a release, to name the change in the code that fits to the error.
- code_runs: the pipeline runs of the repository (GitHub Actions, GitLab, Azure Pipelines) with their result, commit, person and the step that failed. "before": when the errors began, as a full time with its zone (empty: now), and "hours" (how far back, 24 without it, at most 336). Take it when it is asked what was deployed, which pipeline failed, or what ran shortly before a failure. Take the commit of a run to code_changes as "to".
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<CodeRepository> {
        ["acme/shop", "acme/ops"].map(|name| CodeRepository { name: name.to_string(), branch: String::from("main") }).to_vec()
    }

    #[test]
    fn only_connected_repositories_are_read() {
        let ask = |read: Value| checked_code_read(&read, &known());
        let found = ask(json!({"kind": "code_search", "repository": "Shop", "text": "  connection\n refused "})).unwrap();
        assert_eq!((&found["repository"], &found["text"], &found["title"]), (&json!("acme/shop"), &json!("connection refused"), &json!("acme/shop")));
        assert!(ask(json!({"kind": "code_search", "repository": "other/shop", "text": "refused"})).unwrap_err().contains("acme/ops"));
        assert!(ask(json!({"kind": "code_search", "text": "refused"})).is_err(), "two are connected, so one has to be named");
        assert!(checked_code_read(&json!({"kind": "code_search", "text": "refused"}), &known()[..1]).is_ok());
        assert!(checked_code_read(&json!({"kind": "code_search", "text": "refused"}), &[]).is_err());
    }

    #[test]
    fn a_path_and_a_version_stay_plain() {
        let ask = |more: Value| { let mut read = json!({"kind": "code_file", "repository": "shop"}); read.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); checked_code_read(&read, &known()) };
        assert_eq!(ask(json!({"path": "/src/app.py", "line": 0})).unwrap()["line"], 1);
        assert!(ask(json!({})).is_err() && ask(json!({"path": "src/../../etc"})).is_err() && ask(json!({"path": "a\\b"})).is_err());
        assert_eq!(ask(json!({"kind": "code_changes", "from": "r.azurecr.io/shop:3fa9c1d", "to": "r.azurecr.io/shop@sha256:ab"})).unwrap()["hours"], 72);
        for bad in [json!({"from": "a"}), json!({"to": "a b"}), json!({"to": "a..b"}), json!({"before": "yesterday"})] {
            let mut read = bad.clone();
            read["kind"] = json!("code_changes");
            assert!(ask(read).is_err(), "{bad}");
        }
    }

    #[test]
    fn pipeline_runs_need_a_full_time() {
        let ask = |more: Value| { let mut read = json!({"kind": "code_runs", "repository": "shop"}); read.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); checked_code_read(&read, &known()) };
        let found = ask(json!({"before": "2027-01-02T11:00:00+09:00", "hours": 900})).unwrap();
        assert_eq!((&found["hours"], &found["before"]), (&json!(336), &json!("2027-01-02T11:00:00+09:00")));
        assert_eq!(ask(json!({})).unwrap()["hours"], 24);
        assert!(ask(json!({"before": "10:00"})).is_err());
        assert!(is_code_read(&json!({"kind": "code_runs"})));
    }

    #[test]
    fn a_secret_in_the_code_is_hidden_and_its_name_stays() {
        for (line, seen) in [
            ("password = \"hunter2-secret\"", "password = \"(hidden)\""), ("  \"apiKey\": \"ab12cd34\",", "  \"apiKey\": \"(hidden)\","),
            ("os.getenv('DB_PASSWORD', 'hunter22')", "os.getenv('DB_PASSWORD', '(hidden)')"), ("password = os.getenv(\"DB_PASSWORD\")", "password = os.getenv(\"DB_PASSWORD\")"), ("DB_PASSWORD=hunter22", "DB_PASSWORD= (hidden)"),
            ("url = \"postgres://app:hunter22@db/shop\"", "(hidden) a line with a secret"), ("raise Exception(\"password is wrong\")", "raise Exception(\"password is wrong\")"),
            ("conn = open(\"db\", timeout=2)", "conn = open(\"db\", timeout=2)"), ("token = get_token(user)", "token = get_token(user)"), ("it's 'open", "it's 'open"),
        ] {
            assert_eq!(without_written_secret(line), seen);
        }
    }

    #[test]
    fn the_prompt_says_nothing_without_a_repository() {
        assert!(code_prompt(&[]).is_empty());
        assert!(code_prompt(&known()).contains("- acme/shop (branch main)\n"));
        assert_eq!(CodeRepository::list_from_json(&json!([known()[0].to_json(), {"name": ""}, 3])), known()[..1]);
    }
}
