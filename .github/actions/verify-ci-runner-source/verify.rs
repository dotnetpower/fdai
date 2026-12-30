// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Trusted, standalone Pure-Rust CI source admission verifier.
//! Never imports or executes candidate source; compiles standalone with `rustc` (std-only, 0 external crates).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

const WORKFLOWS: &[&str] = &[
    ".github/workflows/ci.yml",
    ".github/workflows/container-supply-chain.yml",
];

// =========================================================================
// Minimal zero-dependency RFC 8259 JSON parser (for std-only standalone build)
// =========================================================================

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

impl Json {
    fn as_obj(&self) -> Result<&BTreeMap<String, Json>, String> {
        match self {
            Json::Obj(m) => Ok(m),
            _ => Err(String::from("invalid GitHub API evidence")),
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_pos_id(&self) -> Result<i64, String> {
        match self {
            Json::Int(n) if *n > 0 => Ok(*n),
            _ => Err(String::from("invalid GitHub API evidence")),
        }
    }

    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(m) => m.get(key),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self { b: input.as_bytes(), i: 0 }
    }

    fn skip_ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn parse(mut self) -> Result<Json, String> {
        let v = self.parse_val(0)?;
        self.skip_ws();
        if self.i != self.b.len() {
            return Err(String::from("invalid GitHub API evidence"));
        }
        Ok(v)
    }

    fn parse_val(&mut self, depth: usize) -> Result<Json, String> {
        if depth > 64 {
            return Err(String::from("invalid GitHub API evidence"));
        }
        self.skip_ws();
        let &ch = self.b.get(self.i).ok_or_else(|| String::from("invalid GitHub API evidence"))?;
        match ch {
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b'"' => self.parse_str().map(Json::Str),
            b't' => self.expect_lit(b"true", Json::Bool(true)),
            b'f' => self.expect_lit(b"false", Json::Bool(false)),
            b'n' => self.expect_lit(b"null", Json::Null),
            b'-' | b'0'..=b'9' => self.parse_num(),
            _ => Err(String::from("invalid GitHub API evidence")),
        }
    }

    fn expect_lit(&mut self, lit: &[u8], val: Json) -> Result<Json, String> {
        if self.b.get(self.i..self.i + lit.len()) == Some(lit) {
            self.i += lit.len();
            Ok(val)
        } else {
            Err(String::from("invalid GitHub API evidence"))
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err(String::from("invalid GitHub API evidence"));
        }
        self.i += 1;
        let mut out = String::new();
        while self.i < self.b.len() {
            let byte = self.b[self.i];
            self.i += 1;
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self.b.get(self.i).ok_or_else(|| String::from("invalid GitHub API evidence"))?;
                    self.i += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hex = self.b.get(self.i..self.i + 4).ok_or_else(|| String::from("invalid GitHub API evidence"))?;
                            self.i += 4;
                            let hs = std::str::from_utf8(hex).map_err(|_| String::from("invalid GitHub API evidence"))?;
                            let code = u32::from_str_radix(hs, 16).map_err(|_| String::from("invalid GitHub API evidence"))?;
                            if let Some(c) = char::from_u32(code) {
                                out.push(c);
                            }
                        }
                        _ => return Err(String::from("invalid GitHub API evidence")),
                    }
                }
                c if c < 0x80 => out.push(char::from(c)),
                _ => {
                    // UTF-8 multi-byte sequence
                    let start = self.i - 1;
                    while self.i < self.b.len() && (self.b[self.i] & 0b1100_0000) == 0b1000_0000 {
                        self.i += 1;
                    }
                    let s = std::str::from_utf8(&self.b[start..self.i])
                        .map_err(|_| String::from("invalid GitHub API evidence"))?;
                    out.push_str(s);
                }
            }
        }
        Err(String::from("invalid GitHub API evidence"))
    }

    fn parse_num(&mut self) -> Result<Json, String> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
            self.i += 1;
        }
        let mut is_float = false;
        if self.b.get(self.i) == Some(&b'.') {
            is_float = true;
            self.i += 1;
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            is_float = true;
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        let s = std::str::from_utf8(&self.b[start..self.i])
            .map_err(|_| String::from("invalid GitHub API evidence"))?;
        if is_float {
            let f: f64 = s.parse().map_err(|_| String::from("invalid GitHub API evidence"))?;
            Ok(Json::Float(f))
        } else {
            let n: i64 = s.parse().map_err(|_| String::from("invalid GitHub API evidence"))?;
            Ok(Json::Int(n))
        }
    }

    fn parse_arr(&mut self, depth: usize) -> Result<Json, String> {
        self.i += 1;
        let mut out = Vec::new();
        self.skip_ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(Json::Arr(out));
        }
        loop {
            out.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Arr(out));
                }
                _ => return Err(String::from("invalid GitHub API evidence")),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<Json, String> {
        self.i += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(Json::Obj(map));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err(String::from("invalid GitHub API evidence"));
            }
            self.i += 1;
            let v = self.parse_val(depth)?;
            map.insert(k, v);
            self.skip_ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Obj(map));
                }
                _ => return Err(String::from("invalid GitHub API evidence")),
            }
        }
    }
}

fn parse_json(raw: &str) -> Result<Json, String> {
    JsonParser::new(raw).parse()
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((triple >> 18) & 0x3f) as usize]));
        out.push(char::from(TABLE[((triple >> 12) & 0x3f) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[((triple >> 6) & 0x3f) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[(triple & 0x3f) as usize])
        } else {
            '='
        });
    }
    out
}

fn require(cond: bool, msg: &str) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(msg.to_string())
    }
}

fn is_sha40(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn validate_commit<'a>(v: Option<&'a Json>) -> Result<&'a str, String> {
    let s = v.and_then(Json::as_str).ok_or_else(|| String::from("invalid commit evidence"))?;
    require(is_sha40(s), "invalid commit evidence")?;
    Ok(s)
}

fn is_valid_repo(s: &str) -> bool {
    let Some((owner, name)) = s.split_once('/') else { return false };
    !owner.is_empty()
        && !name.is_empty()
        && !name.contains('/')
        && owner.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

fn is_valid_login(s: &str) -> bool {
    let base = s.strip_suffix("[bot]").unwrap_or(s);
    !base.is_empty()
        && base.as_bytes()[0].is_ascii_alphanumeric()
        && base.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn is_pr_merge_ref(s: &str) -> Option<i64> {
    let mid = s.strip_prefix("refs/pull/")?.strip_suffix("/merge")?;
    if mid.is_empty() || mid.starts_with('0') || !mid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    mid.parse::<i64>().ok()
}

fn is_release_tag_ref(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("refs/tags/v") else { return false };
    !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[derive(Clone, Debug)]
struct Context {
    repository: String,
    repository_id: i64,
    run_id: i64,
    run_attempt: i64,
    event_name: String,
    git_ref: String,
    sha: String,
    workflow_ref: String,
    workflow_sha: String,
    actor: String,
    actor_id: i64,
    triggering_actor: String,
    target_sha: String,
    workflow_path: String,
    origin_url: String,
}

impl Context {
    fn validate(&self) -> Result<(), String> {
        require(is_valid_repo(&self.repository), "invalid repository binding")?;
        require(
            self.repository_id > 0 && self.run_id > 0 && self.run_attempt > 0 && self.actor_id > 0,
            "invalid GitHub API evidence",
        )?;
        require(
            is_valid_login(&self.actor) && is_valid_login(&self.triggering_actor),
            "invalid actor binding",
        )?;
        require(WORKFLOWS.contains(&self.workflow_path.as_str()), "CI workflow path required")?;
        require(
            self.origin_url == format!("https://github.com/{}.git", self.repository),
            "invalid repository origin",
        )?;
        require(
            is_sha40(&self.target_sha)
                && self.target_sha == self.sha
                && self.target_sha == self.workflow_sha,
            "target must match this run and workflow revision",
        )?;
        require(
            self.workflow_ref == format!("{}/{}@{}", self.repository, self.workflow_path, self.git_ref),
            "invalid workflow ref binding",
        )?;
        if self.event_name == "pull_request" {
            require(is_pr_merge_ref(&self.git_ref).is_some(), "PR merge ref required")?;
        } else {
            require(
                matches!(self.event_name.as_str(), "push" | "workflow_dispatch" | "release")
                    && (self.git_ref == "refs/heads/main" || is_release_tag_ref(&self.git_ref)),
                "protected main or release ref required",
            )?;
        }
        Ok(())
    }

    fn from_env() -> Result<Self, String> {
        let parse_pos = |key: &str| -> Result<i64, String> {
            let v = env::var(key).unwrap_or_default();
            require(
                !v.is_empty() && !v.starts_with('0') && v.bytes().all(|b| b.is_ascii_digit()),
                "invalid run context",
            )?;
            v.parse::<i64>().map_err(|_| String::from("invalid run context"))
        };
        let get = |key: &str| env::var(key).unwrap_or_default();
        let ctx = Self {
            repository: get("CI_REPOSITORY"),
            repository_id: parse_pos("CI_REPOSITORY_ID")?,
            run_id: parse_pos("CI_RUN_ID")?,
            run_attempt: parse_pos("CI_RUN_ATTEMPT")?,
            event_name: get("CI_EVENT_NAME"),
            git_ref: get("CI_REF"),
            sha: get("CI_SHA"),
            workflow_ref: get("CI_WORKFLOW_REF"),
            workflow_sha: get("CI_WORKFLOW_SHA"),
            actor: get("CI_ACTOR"),
            actor_id: parse_pos("CI_ACTOR_ID")?,
            triggering_actor: get("CI_TRIGGERING_ACTOR"),
            target_sha: get("CI_TARGET_SHA"),
            workflow_path: get("CI_WORKFLOW_PATH"),
            origin_url: get("CI_ORIGIN_URL"),
        };
        ctx.validate()?;
        Ok(ctx)
    }
}

struct ApiEvidence {
    repository: Json,
    run: Json,
    workflow: Json,
    main: Json,
    pull_request: Option<Json>,
    permission: Option<Json>,
}

struct GitEvidence {
    main_sha: String,
    target_sha: String,
    workflow_equal: bool,
    /// The target itself, or the first parent of a PR merge commit, is on protected main.
    ancestor: bool,
    parents: Vec<String>,
    head_sha: Option<String>,
    merge_sha: Option<String>,
    release_sha: Option<String>,
}

fn repo_matches(val: Option<&Json>, ctx: &Context) -> Result<bool, String> {
    let v = val.ok_or_else(|| String::from("invalid GitHub API evidence"))?;
    let _ = v.as_obj()?;
    let id = v.get("id").ok_or_else(|| String::from("invalid GitHub API evidence"))?.as_pos_id()?;
    Ok(id == ctx.repository_id && v.get("full_name").and_then(Json::as_str) == Some(ctx.repository.as_str()))
}

fn actor_matches(val: Option<&Json>, login: &str, actor_id: Option<i64>) -> Result<bool, String> {
    let v = val.ok_or_else(|| String::from("invalid GitHub API evidence"))?;
    let _ = v.as_obj()?;
    let obs_id = v.get("id").ok_or_else(|| String::from("invalid GitHub API evidence"))?.as_pos_id()?;
    Ok(v.get("login").and_then(Json::as_str) == Some(login)
        && actor_id.is_none_or(|expected| obs_id == expected))
}

fn admit(ctx: &Context, api: &ApiEvidence, git: &GitEvidence) -> Result<(), String> {
    ctx.validate()?;
    require(repo_matches(Some(&api.repository), ctx)?, "repository binding mismatch")?;
    require(
        api.repository.get("default_branch").and_then(Json::as_str) == Some("main"),
        "protected main required",
    )?;
    let run = &api.run;
    let run_id = run.get("id").ok_or_else(|| String::from("invalid GitHub API evidence"))?.as_pos_id()?;
    let run_att = run.get("run_attempt").ok_or_else(|| String::from("invalid GitHub API evidence"))?.as_pos_id()?;
    let run_status = run.get("status").and_then(Json::as_str).unwrap_or("");
    let conclusion_null = matches!(run.get("conclusion"), Some(Json::Null) | None);
    require(
        run_id == ctx.run_id
            && run_att == ctx.run_attempt
            && run.get("event").and_then(Json::as_str) == Some(ctx.event_name.as_str())
            && repo_matches(run.get("repository"), ctx)?
            && run.get("path").and_then(Json::as_str) == Some(ctx.workflow_path.as_str())
            && matches!(run_status, "queued" | "in_progress")
            && conclusion_null
            && actor_matches(run.get("actor"), &ctx.actor, Some(ctx.actor_id))?
            && actor_matches(run.get("triggering_actor"), &ctx.triggering_actor, None)?,
        "workflow run binding mismatch",
    )?;
    let wf_id = api.workflow.get("id").ok_or_else(|| String::from("invalid GitHub API evidence"))?.as_pos_id()?;
    let run_wf_id = run.get("workflow_id").ok_or_else(|| String::from("invalid GitHub API evidence"))?.as_pos_id()?;
    require(
        wf_id == run_wf_id
            && api.workflow.get("path").and_then(Json::as_str) == Some(ctx.workflow_path.as_str())
            && api.workflow.get("state").and_then(Json::as_str) == Some("active"),
        "workflow identity mismatch",
    )?;
    let main_commit = validate_commit(api.main.get("commit").and_then(|c| c.get("sha")))?;
    require(
        api.main.get("name").and_then(Json::as_str) == Some("main")
            && api.main.get("protected").and_then(Json::as_bool) == Some(true)
            && main_commit == git.main_sha,
        "protected main binding mismatch",
    )?;
    require(is_sha40(&git.target_sha) && git.target_sha == ctx.target_sha, "target object mismatch")?;

    if ctx.event_name != "pull_request" {
        let stripped_ref = ctx
            .git_ref
            .strip_prefix("refs/heads/")
            .or_else(|| ctx.git_ref.strip_prefix("refs/tags/"))
            .unwrap_or(&ctx.git_ref);
        require(
            validate_commit(run.get("head_sha"))? == ctx.target_sha
                && run.get("head_branch").and_then(Json::as_str) == Some(stripped_ref),
            "protected run revision mismatch",
        )?;
        require(git.ancestor, "target must be an ancestor of protected origin/main")?;
        require(git.workflow_equal, "workflow controls differ from protected origin/main")?;
        if ctx.git_ref.starts_with("refs/tags/") {
            require(
                git.release_sha.as_deref() == Some(ctx.target_sha.as_str()),
                "release tag binding mismatch",
            )?;
        }
        return Ok(());
    }

    let pr = api.pull_request.as_ref().ok_or_else(|| String::from("invalid GitHub API evidence"))?;
    let _ = pr.as_obj()?;
    let pr_num = is_pr_merge_ref(&ctx.git_ref).ok_or_else(|| String::from("PR merge ref required"))?;
    require(
        pr.get("number").ok_or_else(|| String::from("invalid GitHub API evidence"))?.as_pos_id()? == pr_num
            && pr.get("state").and_then(Json::as_str) == Some("open")
            && pr.get("merged").and_then(Json::as_bool) == Some(false),
        "current open PR required",
    )?;
    let base = pr.get("base").ok_or_else(|| String::from("invalid GitHub API evidence"))?;
    let head = pr.get("head").ok_or_else(|| String::from("invalid GitHub API evidence"))?;
    let _ = base.as_obj()?;
    let _ = head.as_obj()?;
    let head_repo = head.get("repo").ok_or_else(|| String::from("invalid GitHub API evidence"))?;
    let head_repo_id = head_repo.get("id").ok_or_else(|| String::from("invalid GitHub API evidence"))?.as_pos_id()?;
    require(
        repo_matches(base.get("repo"), ctx)?
            && base.get("ref").and_then(Json::as_str) == Some("main"),
        "PR base repository mismatch",
    )?;
    let head_sha = validate_commit(head.get("sha"))?;
    let head_ref = head.get("ref").and_then(Json::as_str).unwrap_or("");
    require(
        validate_commit(run.get("head_sha"))? == head_sha
            && !head_ref.is_empty()
            && run.get("head_branch").and_then(Json::as_str) == Some(head_ref),
        "stale PR head or run binding",
    )?;
    require(
        validate_commit(pr.get("merge_commit_sha"))? == ctx.target_sha
            && git.merge_sha.as_deref() == Some(ctx.target_sha.as_str())
            && git.head_sha.as_deref() == Some(head_sha)
            && git.parents.len() == 2
            && git.parents[1] == head_sha,
        "PR merge object binding mismatch",
    )?;
    // The API `base.sha` is not compared: after a push to a branch that is behind main it keeps an
    // older main commit, while GitHub builds the merge commit on the current one.
    require(git.ancestor, "PR merge base must be an ancestor of protected origin/main")?;
    if head_repo_id == ctx.repository_id {
        require(repo_matches(Some(head_repo), ctx)?, "PR head repository mismatch")?;
        if !git.workflow_equal {
            let perm = api.permission.as_ref().ok_or_else(|| String::from("invalid GitHub API evidence"))?;
            let _ = perm.as_obj()?;
            let level = perm.get("permission").and_then(Json::as_str).unwrap_or("");
            require(
                actor_matches(perm.get("user"), &ctx.actor, Some(ctx.actor_id))?
                    && matches!(level, "write" | "maintain" | "admin"),
                "workflow edits require current repository write permission",
            )?;
        }
    } else {
        require(
            git.workflow_equal,
            "external PR workflow controls differ from protected origin/main",
        )?;
    }
    Ok(())
}

fn github_get(token: &str, path: &str) -> Result<Json, String> {
    require(!token.is_empty() && !token.contains('\n') && !token.contains('\r'), "GitHub token required")?;
    let url = format!("https://api.github.com{path}");
    let out = Command::new("/usr/bin/curl")
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--proto",
            "=https",
            "--tlsv1.2",
            "--max-redirs",
            "0",
            "--max-time",
            "15",
            "--noproxy",
            "*",
            "-H",
            &format!("Authorization: Bearer {token}"),
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "X-GitHub-Api-Version: 2022-11-28",
            "-H",
            "User-Agent: fdai-ci-source-admission",
            &url,
        ])
        .output()
        .map_err(|_| String::from("GitHub API request failed"))?;
    require(out.status.success(), "GitHub API request failed")?;
    require(out.stdout.len() <= 2_000_000, "invalid GitHub API evidence")?;
    let text = String::from_utf8(out.stdout).map_err(|_| String::from("invalid GitHub API evidence"))?;
    let parsed = parse_json(&text)?;
    let _ = parsed.as_obj()?;
    Ok(parsed)
}

struct BareGit {
    dir: PathBuf,
    auth_header: String,
}

impl BareGit {
    fn new(dir: PathBuf, token: &str) -> Result<Self, String> {
        fs::create_dir_all(&dir).map_err(|_| String::from("git evidence unavailable"))?;
        let auth = base64_encode(format!("x-access-token:{token}").as_bytes());
        let g = Self {
            dir,
            auth_header: format!("AUTHORIZATION: basic {auth}"),
        };
        g.call(&["init", "--bare", "--template="], false)?;
        Ok(g)
    }

    fn call(&self, args: &[&str], allow_diff: bool) -> Result<(i32, Vec<u8>), String> {
        let out = Command::new("/usr/bin/git")
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.https://github.com/.extraheader")
            .env("GIT_CONFIG_VALUE_0", &self.auth_header)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .args([
                "-c",
                "credential.helper=",
                "-c",
                "http.followRedirects=false",
                "-c",
                "core.hooksPath=/dev/null",
                "-C",
            ])
            .arg(&self.dir)
            .args(args)
            .output()
            .map_err(|_| String::from("git evidence unavailable"))?;
        let code = out.status.code().unwrap_or(2);
        require(code == 0 || (allow_diff && code == 1), "git evidence unavailable")?;
        Ok((code, out.stdout))
    }

    fn resolve(&self, git_ref: &str) -> Result<String, String> {
        let spec = format!("{git_ref}^{{commit}}");
        let (_, stdout) = self.call(&["rev-parse", "--verify", &spec], false)?;
        let s = String::from_utf8_lossy(&stdout).trim().to_string();
        require(is_sha40(&s), "invalid commit evidence")?;
        Ok(s)
    }

    fn collect_evidence(&self, ctx: &Context) -> Result<GitEvidence, String> {
        self.call(&["remote", "add", "origin", &ctx.origin_url], false)?;
        let mut refs = vec![
            String::from("+refs/heads/main:refs/admission/main"),
            ctx.target_sha.clone(),
        ];
        let is_pr = ctx.event_name == "pull_request";
        if is_pr {
            let prefix = ctx.git_ref.strip_suffix("/merge").unwrap_or(&ctx.git_ref);
            refs.push(format!("+{prefix}/merge:refs/admission/merge"));
            refs.push(format!("+{prefix}/head:refs/admission/head"));
        } else if ctx.git_ref.starts_with("refs/tags/") {
            refs.push(format!("+{}:refs/admission/release", ctx.git_ref));
        }
        // Use a blobless partial fetch so commit/tree history is verified without downloading
        // unrelated repository blobs; cat-file lazily fetches only the two workflow blobs.
        // Never limit the depth: a shallow boundary would cut the ancestry checks below.
        let mut fetch_args = vec!["fetch", "--filter=blob:none", "--force", "--no-tags", "origin"];
        for r in &refs {
            fetch_args.push(r.as_str());
        }
        self.call(&fetch_args, false)?;
        let target = self.resolve(&ctx.target_sha)?;
        let main = self.resolve("refs/admission/main")?;
        let target_blob = self.call(&["cat-file", "blob", &format!("{target}:{}", ctx.workflow_path)], false)?.1;
        let main_blob = self.call(&["cat-file", "blob", &format!("{main}:{}", ctx.workflow_path)], false)?.1;
        let equal = target_blob == main_blob;
        let (_, rev_out) = self.call(&["rev-list", "--parents", "-n", "1", &target], false)?;
        let rev_str = String::from_utf8_lossy(&rev_out);
        let mut parents = Vec::new();
        for tok in rev_str.split_whitespace().skip(1) {
            require(is_sha40(tok), "invalid commit evidence")?;
            parents.push(tok.to_string());
        }
        let on_main = if is_pr { parents.first() } else { Some(&target) };
        let ancestor = match on_main {
            Some(commit) => self.call(&["merge-base", "--is-ancestor", commit, &main], true)?.0 == 0,
            None => false,
        };
        Ok(GitEvidence {
            main_sha: main,
            target_sha: target,
            workflow_equal: equal,
            ancestor,
            parents,
            head_sha: if is_pr { Some(self.resolve("refs/admission/head")?) } else { None },
            merge_sha: if is_pr { Some(self.resolve("refs/admission/merge")?) } else { None },
            release_sha: if ctx.git_ref.starts_with("refs/tags/") {
                Some(self.resolve("refs/admission/release")?)
            } else {
                None
            },
        })
    }
}

fn run_admission() -> Result<(), String> {
    let ctx = Context::from_env()?;
    let token = env::var("CI_GITHUB_TOKEN").unwrap_or_default();
    let prefix = format!("/repos/{}", ctx.repository);
    let repository = github_get(&token, &prefix)?;
    let run = github_get(&token, &format!("{prefix}/actions/runs/{}", ctx.run_id))?;
    let wf_id = run
        .get("workflow_id")
        .ok_or_else(|| String::from("invalid GitHub API evidence"))?
        .as_pos_id()?;
    let workflow = github_get(&token, &format!("{prefix}/actions/workflows/{wf_id}"))?;
    let main = github_get(&token, &format!("{prefix}/branches/main"))?;

    let tmp_dir = env::temp_dir().join(format!("ci-admission-{}", std::process::id()));
    let git = BareGit::new(tmp_dir.clone(), &token)?;
    let evidence_res = git.collect_evidence(&ctx);
    let _ = fs::remove_dir_all(&tmp_dir);
    let evidence = evidence_res?;

    let mut pr = None;
    let mut permission = None;
    if ctx.event_name == "pull_request" {
        let num = is_pr_merge_ref(&ctx.git_ref).ok_or_else(|| String::from("PR merge ref required"))?;
        let pr_doc = github_get(&token, &format!("{prefix}/pulls/{num}"))?;
        let head_repo_id = pr_doc
            .get("head")
            .and_then(|h| h.get("repo"))
            .and_then(|r| r.get("id"))
            .ok_or_else(|| String::from("invalid GitHub API evidence"))?
            .as_pos_id()?;
        if head_repo_id == ctx.repository_id && !evidence.workflow_equal {
            permission = Some(github_get(
                &token,
                &format!("{prefix}/collaborators/{}/permission", ctx.actor),
            )?);
        }
        pr = Some(pr_doc);
    }
    admit(
        &ctx,
        &ApiEvidence {
            repository,
            run,
            workflow,
            main,
            pull_request: pr,
            permission,
        },
        &evidence,
    )
}

fn main() -> ExitCode {
    match run_admission() {
        Ok(()) => {
            println!("CI source admission verified");
            ExitCode::SUCCESS
        }
        Err(msg) => {
            eprintln!("CI source admission denied: {msg}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_parser_and_context_validation_work() {
        let doc = parse_json(r#"{"id":42,"full_name":"dotnetpower/fdai","protected":true,"conclusion":null,"arr":[1,2]}"#);
        assert!(doc.is_ok());
        if let Ok(j) = doc {
            assert_eq!(j.get("id").and_then(|v| v.as_pos_id().ok()), Some(42));
            assert_eq!(j.get("full_name").and_then(Json::as_str), Some("dotnetpower/fdai"));
            assert_eq!(j.get("protected").and_then(Json::as_bool), Some(true));
        }
        assert_eq!(base64_encode(b"x-access-token:abc"), "eC1hY2Nlc3MtdG9rZW46YWJj");
        assert_eq!(is_pr_merge_ref("refs/pull/123/merge"), Some(123));
        assert_eq!(is_pr_merge_ref("refs/pull/0/merge"), None);
        assert!(is_release_tag_ref("refs/tags/v0.1.304"));
        assert!(!is_release_tag_ref("refs/tags/latest"));
    }

    const OLD_MAIN: &str = "1111111111111111111111111111111111111111";
    const MAIN: &str = "2222222222222222222222222222222222222222";
    const HEAD: &str = "3333333333333333333333333333333333333333";
    const MERGE: &str = "4444444444444444444444444444444444444444";
    const OTHER: &str = "5555555555555555555555555555555555555555";

    fn json(text: &str) -> Json {
        parse_json(text).expect("test JSON")
    }

    fn pr_context(target: &str, origin_url: &str) -> Context {
        let path = ".github/workflows/ci.yml";
        Context {
            repository: "o/r".into(),
            repository_id: 7,
            run_id: 9,
            run_attempt: 1,
            event_name: "pull_request".into(),
            git_ref: "refs/pull/5/merge".into(),
            sha: target.into(),
            workflow_ref: format!("o/r/{path}@refs/pull/5/merge"),
            workflow_sha: target.into(),
            actor: "dev".into(),
            actor_id: 3,
            triggering_actor: "dev".into(),
            target_sha: target.into(),
            workflow_path: path.into(),
            origin_url: origin_url.into(),
        }
    }

    /// Admits PR 5, whose API record still names `OLD_MAIN` as its base.
    fn admit_pr(base_ref: &str, merge_commit: &str, git: &GitEvidence) -> Result<(), String> {
        let repo = r#"{"id":7,"full_name":"o/r","default_branch":"main"}"#;
        let user = r#"{"id":3,"login":"dev"}"#;
        let api = ApiEvidence {
            repository: json(repo),
            run: json(&format!(
                r#"{{"id":9,"run_attempt":1,"status":"in_progress","conclusion":null,"event":"pull_request",
                "repository":{repo},"path":".github/workflows/ci.yml","actor":{user},"triggering_actor":{user},
                "workflow_id":8,"head_sha":"{HEAD}","head_branch":"topic"}}"#
            )),
            workflow: json(r#"{"id":8,"path":".github/workflows/ci.yml","state":"active"}"#),
            main: json(&format!(r#"{{"name":"main","protected":true,"commit":{{"sha":"{MAIN}"}}}}"#)),
            pull_request: Some(json(&format!(
                r#"{{"number":5,"state":"open","merged":false,"merge_commit_sha":"{merge_commit}",
                "base":{{"ref":"{base_ref}","sha":"{OLD_MAIN}","repo":{repo}}},
                "head":{{"ref":"topic","sha":"{HEAD}","repo":{repo}}}}}"#
            ))),
            permission: None,
        };
        admit(&pr_context(MERGE, "https://github.com/o/r.git"), &api, git)
    }

    fn pr_evidence(parents: &[&str], ancestor: bool) -> GitEvidence {
        GitEvidence {
            main_sha: MAIN.into(),
            target_sha: MERGE.into(),
            workflow_equal: true,
            ancestor,
            parents: parents.iter().map(|p| (*p).to_string()).collect(),
            head_sha: Some(HEAD.into()),
            merge_sha: Some(MERGE.into()),
            release_sha: None,
        }
    }

    #[test]
    fn pr_is_admitted_when_only_the_api_base_is_stale() {
        assert_eq!(admit_pr("main", MERGE, &pr_evidence(&[MAIN, HEAD], true)), Ok(()));
        assert_eq!(admit_pr("main", MERGE, &pr_evidence(&[OLD_MAIN, HEAD], true)), Ok(()));
    }

    #[test]
    fn pr_merge_commit_must_join_protected_main_and_the_exact_head() {
        let binding = Err(String::from("PR merge object binding mismatch"));
        for parents in [
            &[][..],
            &[HEAD],
            &[MAIN],
            &[MAIN, OTHER],
            &[HEAD, MAIN],
            &[MAIN, HEAD, OTHER],
        ] {
            assert_eq!(admit_pr("main", MERGE, &pr_evidence(parents, true)), binding, "{parents:?}");
        }
        assert_eq!(admit_pr("main", OTHER, &pr_evidence(&[MAIN, HEAD], true)), binding);
        let mut moved = pr_evidence(&[MAIN, HEAD], true);
        moved.merge_sha = Some(OTHER.into());
        assert_eq!(admit_pr("main", MERGE, &moved), binding);
        let mut pushed = pr_evidence(&[MAIN, HEAD], true);
        pushed.head_sha = Some(OTHER.into());
        assert_eq!(admit_pr("main", MERGE, &pushed), binding);

        assert_eq!(
            admit_pr("main", MERGE, &pr_evidence(&[OTHER, HEAD], false)),
            Err(String::from("PR merge base must be an ancestor of protected origin/main"))
        );
        assert_eq!(
            admit_pr("topic-base", MERGE, &pr_evidence(&[MAIN, HEAD], true)),
            Err(String::from("PR base repository mismatch"))
        );
    }

    #[test]
    fn git_evidence_follows_the_first_merge_parent_through_main_history() {
        let root = env::temp_dir().join(format!("ci-admission-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let origin = root.join("origin");
        fs::create_dir_all(origin.join(".github/workflows")).expect("test directory");
        let run = |args: &[&str]| -> String {
            let out = Command::new("/usr/bin/git")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"])
                .arg("-C")
                .arg(&origin)
                .args(args)
                .output()
                .expect("git");
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let commit = |message: &str| {
            run(&["commit", "-q", "--allow-empty", "-m", message]);
            run(&["rev-parse", "HEAD"])
        };
        run(&["init", "-q", "-b", "main"]);
        fs::write(origin.join(".github/workflows/ci.yml"), "name: CI\n").expect("test workflow");
        run(&["add", "."]);
        let first = commit("first");
        run(&["checkout", "-q", "-b", "topic"]);
        let head = commit("topic");
        let unrelated = run(&["commit-tree", "-m", "unrelated", "HEAD^{tree}"]);
        run(&["checkout", "-q", "main"]);
        for n in 0..5 {
            commit(&format!("main {n}"));
        }
        let main = run(&["rev-parse", "main"]);
        run(&["update-ref", "refs/pull/5/head", &head]);

        // The base is main itself, a much older main commit, or a commit that main never had.
        let bases = vec![(&main, true), (&first, true), (&unrelated, false)];
        for (n, (base, expected)) in bases.into_iter().enumerate() {
            let merge = run(&["commit-tree", "-p", base, "-p", &head, "-m", "merge", "main^{tree}"]);
            run(&["update-ref", "refs/pull/5/merge", &merge]);
            let git = BareGit::new(root.join(format!("bare{n}")), "token").expect("bare repository");
            let evidence = git
                .collect_evidence(&pr_context(&merge, &origin.to_string_lossy()))
                .expect("git evidence");
            assert_eq!(evidence.parents, [base.clone(), head.clone()]);
            assert_eq!(evidence.ancestor, expected, "base {n}");
        }
        let _ = fs::remove_dir_all(&root);
    }
}
