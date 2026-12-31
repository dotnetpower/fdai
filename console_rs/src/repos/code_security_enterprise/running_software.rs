// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Keeps a list of the packages of everything that runs, and compares it with every new vulnerability list.
//!
//! An image is read once and never for a second time while its digest stays the same. A tag can move, so its
//! digest is asked for every day. When the vulnerability lists change, the stored package lists are compared
//! again, which needs neither the registry nor the image. What could not be read keeps its reason.
//! Of several Consoles only one reads and compares. The others store what a person let them read, and wait.

use super::image_scan::{save_result, Target};
use super::list_renewal::renew_lists;
use super::one_worker::{compare_again_sql, is_compared, next, works_here, Lists, Next};
use super::running_images::RunningImages;
use super::*;
use fdai_adapter_cloud::KeylessAzureAdapter;
use fdai_http_runtime::registry_image::pull_token;
use std::process::Stdio;
use tokio::io::AsyncWriteExt as _;

/// A gateway in front of the Console ends a request after four minutes.
pub(super) const PERSON_WAITS: Duration = Duration::from_secs(180);
const WORKER_WAITS: Duration = Duration::from_secs(1_200);
/// The processors that clusters and Container Apps use. Without a match, the only image of a name counts.
const PLATFORMS: &str = "linux/amd64,linux/arm64,windows/amd64";
const DAY_S: i64 = 86_400;
/// A target that cannot be read is tried a few times a day.
const RETRY_AFTER_S: i64 = 6 * 3_600;
/// So many images of one registry in a row that cannot be reached, then the round goes on with the next registry.
const SILENT_LIMIT: u32 = 3;
/// The content behind a digest never changes. Reading it again brings what a newer analyzer finds.
const READ_AGAIN_AFTER_S: i64 = 30 * DAY_S;
const FORGET_AFTER_DAYS: u32 = 7;
/// Reading stops here, so that the repositories and the comparison also get their turn.
const ROUND: Duration = Duration::from_secs(900);
const LISTS_RETRY_S: i64 = 3_600;
/// What a person let a Console read is compared within seconds, also when another Console does it.
const COMPARE_EVERY: Duration = Duration::from_secs(5);
const RESULT_WAITS: Duration = Duration::from_secs(45);
const MAX_CONTENTS_BYTES: usize = 64 * 1024 * 1024;
pub(crate) const RESOURCE: &str = "resource://";

/// The analyzer with the saved settings. It never sees a credential of this Console.
pub(super) fn analyzer(repo_root: &Path) -> Result<Command, String> {
    let (program, _) = resolve_fdai_code_analyzer_binary(repo_root).ok_or_else(|| String::from("fdai_code_analyzer_not_installed"))?;
    // fdai-ignore: fdai-ql/rust-command-injection reason=the server picks the program from fixed places and starts it without a shell
    let mut cmd = Command::new(program);
    super::analyzer_lane::pass_saved_settings(&mut cmd);
    Ok(cmd)
}

/// Runs the analyzer and returns what it prints.
pub(super) async fn run_with_input(mut cmd: Command, input: String, limit: Duration) -> Result<String, String> {
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|_| String::from("image_scan_exec_failed"))?;
    let stdin = child.stdin.take();
    let feed = async move {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(input.as_bytes()).await;
        }
    };
    let ((), out) = tokio::time::timeout(limit, async { tokio::join!(feed, child.wait_with_output()) })
        .await
        .map_err(|_| String::from("image_scan_timeout"))?;
    let out = out.map_err(|_| String::from("image_scan_exec_failed"))?;
    if !out.status.success() {
        return Err(format!("image_scan_failed:{}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    if out.stdout.len() > MAX_CONTENTS_BYTES {
        return Err(String::from("image_scan_output_too_large"));
    }
    String::from_utf8(out.stdout).map_err(|_| String::from("image_scan_utf8_error"))
}

/// `(host, repository)` of an image in a registry.
fn registry_of(target: &str) -> Option<(&str, &str)> {
    let name = target.strip_prefix("registry://")?.split('@').next()?;
    let (host, path) = name.split_once('/')?;
    Some((host, path.rsplit_once(':').map_or(path, |(repository, _)| repository)))
}

/// Asks the analyzer about an image. The identity of the Console signs in to an Azure registry, and only
/// the right to pull this one repository is handed over.
async fn ask(repo_root: &Path, args: &[&str], target: &str, limit: Duration) -> Result<String, String> {
    let mut cmd = analyzer(repo_root)?;
    cmd.args(args).arg(target);
    if let Some((host, repository)) = registry_of(target).filter(|(host, _)| host.to_ascii_lowercase().ends_with(".azurecr.io")) {
        let adapter = KeylessAzureAdapter::try_new(None).map_err(|reason| format!("registry_sign_in_failed:{reason}"))?;
        let identity = adapter.acquire_bearer_token("https://management.azure.com/", None).await.map_err(|reason| format!("registry_sign_in_failed:{reason}"))?;
        let token = pull_token(host, repository, &identity).await?;
        cmd.env("FDAI_REGISTRY_TOKEN", token).env("FDAI_REGISTRY_TOKEN_HOST", host);
    }
    run_with_input(cmd, String::new(), limit).await.map(|text| text.trim().to_owned())
}

/// Reads the packages of an image in the isolated process of the analyzer.
pub(super) async fn read_software(repo_root: &Path, target: &str, limit: Duration) -> Result<String, String> {
    if target.starts_with("registry://") {
        ask(repo_root, &["list-image", "--platforms", PLATFORMS], target, limit).await
    } else {
        ask(repo_root, &["list-image"], target, limit).await
    }
}

/// Why something could not be read, as a word that every screen can explain.
pub(super) fn failure_code(reason: &str) -> &'static str {
    let low = reason.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| low.contains(word));
    if has(&["closed to this network"]) {
        "registry_closed"
    } else if has(&["error: 401", "error: 403", "http 401", "http 403", "refused"]) && !has(&["connection refused", "refused symlink"]) {
        "no_permission"
    } else if has(&["sign_in_failed"]) {
        "sign_in"
    } else if has(&["error: 404", "http 404", "missing_image"]) {
        "not_found"
    } else if has(&["not isolated"]) {
        "isolation"
    } else if has(&["analyzer_not_installed"]) {
        "no_analyzer"
    } else if has(&["failed to connect", "couldn't connect", "connection timed out", "connection timeout", "resolving timed out"]) {
        // A firewall that drops the traffic lets the connection time out. That is no slow image.
        "unreachable"
    } else if has(&["timeout", "timed out", "in time"]) {
        "timeout"
    } else if has(&["curl:", "did not answer", "connection"]) {
        "unreachable"
    } else if has(&["exceeds", "too_large", "larger than", "bomb"]) {
        "too_large"
    } else {
        "not_readable"
    }
}

pub(super) fn digest_of(contents: &str) -> String {
    #[derive(Deserialize)]
    struct Named {
        #[serde(default)]
        digest: String,
    }
    serde_json::from_str::<Named>(contents).map(|named| named.digest).unwrap_or_default()
}

/// Keeps the list of an image that a person asked for, so that it is compared with every new list too.
/// `lists` are the ones that it was compared with, or `None` when that still has to happen.
pub(super) async fn remember(db: &DbHandle, target: &str, repo_id: &str, contents: &str, lists: Option<&Lists>) {
    if !target.starts_with("registry://") {
        return;
    }
    let sql = format!(
        "INSERT INTO code_security_software_inventory (target, origin, repo_id, asked_for, contents, digest, read_at, tried_at, compared_with) \
         VALUES ({}, 'registry', {}, TRUE, {}, {}, NOW(), NOW(), {}) ON CONFLICT (target) DO UPDATE SET repo_id = EXCLUDED.repo_id, \
         asked_for = TRUE, contents = EXCLUDED.contents, digest = EXCLUDED.digest, read_at = NOW(), tried_at = NOW(), failure = '', \
         compared_with = {again};",
        pg_quote_literal(target),
        pg_quote_literal(repo_id),
        pg_quote_literal(contents),
        pg_quote_literal(&digest_of(contents)),
        pg_quote_literal(&lists.map(Lists::text).unwrap_or_default()),
        again = if lists.is_some() { String::from("EXCLUDED.compared_with") } else { compare_again_sql("code_security_software_inventory.compared_with") },
    );
    write(db, &sql).await;
}

/// Stores a package list that did not come from a registry: of a virtual machine or a web app.
pub(crate) async fn store_resource(db: &DbHandle, resource_id: &str, origin: &str, contents: Result<&str, &str>) -> Result<(), String> {
    let (list, failure) = match contents {
        Ok(list) => (list, ""),
        Err(reason) => ("", reason),
    };
    let keep = "code_security_software_inventory";
    // A failed reading never deletes what an earlier one found.
    let sql = format!(
        "INSERT INTO {keep} (target, origin, repo_id, contents, digest, read_at, tried_at, failure) \
         VALUES ({}, {}, 'running-service', {list}, {digest}, CASE WHEN {list} <> '' THEN NOW() END, NOW(), {failure}) \
         ON CONFLICT (target) DO UPDATE SET tried_at = NOW(), failure = EXCLUDED.failure, last_running_at = NOW(), \
           origin = CASE WHEN EXCLUDED.contents = '' THEN {keep}.origin ELSE EXCLUDED.origin END, \
           compared_with = CASE WHEN EXCLUDED.contents = '' THEN {keep}.compared_with ELSE {again} END, \
           digest = CASE WHEN EXCLUDED.contents = '' THEN {keep}.digest ELSE EXCLUDED.digest END, \
           read_at = COALESCE(EXCLUDED.read_at, {keep}.read_at), \
           contents = CASE WHEN EXCLUDED.contents = '' THEN {keep}.contents ELSE EXCLUDED.contents END;",
        pg_quote_literal(&format!("{RESOURCE}{}", resource_id.to_ascii_lowercase())),
        pg_quote_literal(origin),
        list = pg_quote_literal(list),
        digest = pg_quote_literal(&digest_of(list)),
        failure = pg_quote_literal(failure),
        again = compare_again_sql(&format!("{keep}.compared_with")),
    );
    db.execute_code_security_dml(&sql).await.map(|_| ())
}

/// Takes the list that a script printed in a machine or a web app. It is unpacked only in the isolated
/// process, stored without the original, and compared with the vulnerability lists at once.
pub(crate) async fn keep_software_list(db: &DbHandle, repo_root: &Path, resource_id: &str, origin: &str, packed: Result<&str, &str>) -> Result<Value, String> {
    let packed = match packed {
        Ok(packed) => packed,
        Err(reason) => {
            store_resource(db, resource_id, origin, Err(reason)).await?;
            return Ok(json!({ "failure": reason }));
        }
    };
    let mut cmd = analyzer(repo_root)?;
    cmd.arg("read-listing");
    let contents = match run_with_input(cmd, packed.to_owned(), PERSON_WAITS).await {
        Ok(contents) => contents,
        Err(reason) => {
            store_resource(db, resource_id, origin, Err(failure_code(&reason))).await?;
            return Err(reason);
        }
    };
    store_resource(db, resource_id, origin, Ok(&contents)).await?;
    let known: Value = serde_json::from_str(&contents).map_err(|_| String::from("image_scan_invalid_sarif"))?;
    let packages = known["systems"].as_array().into_iter().flatten().filter_map(|s| s["packages"].as_array()).map(Vec::len).sum::<usize>();
    // The instances of a set are compared together, as the set.
    if super::scale_sets::instance_of(&resource_id.to_ascii_lowercase()).is_some() {
        return Ok(json!({ "packages": packages, "compared": false }));
    }
    let compared = compared_result(db, repo_root, &Known::of_resource(resource_id, digest_of(&contents))).await;
    Ok(answer(packages, compared.as_ref()))
}

/// The result for a list that was stored just now. The Console that has the lists compares it.
pub(super) async fn compared_result(db: &DbHandle, repo_root: &Path, of: &Known) -> Option<Value> {
    if works_here() {
        let lists = Lists::here(repo_root)?;
        return compare_one(db, repo_root, of, &lists).await;
    }
    newest_result(db, &of.target, &of.digest).await
}

/// Waits for the Console that compares, and returns what it stored.
pub(super) async fn newest_result(db: &DbHandle, target: &str, digest: &str) -> Option<Value> {
    let target = pg_quote_literal(target);
    let state = format!("SELECT compared_with FROM code_security_software_inventory WHERE target = {target} AND digest = {}", pg_quote_literal(digest));
    let started = Instant::now();
    loop {
        let stored = db.query_single_readonly(&state).await.ok()?.rows.first().map(|row| cell_str(row, 0)).unwrap_or_default();
        if is_compared(&stored) {
            break;
        }
        if started.elapsed() > RESULT_WAITS {
            return None;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    let run = format!(
        "SELECT run_id, repo_id, status, issues_count, sbom_count, coverage_receipt::text, diff_summary::text FROM code_security_scan_run \
         WHERE coverage_receipt->>'image_target' = {target} ORDER BY started_at DESC LIMIT 1"
    );
    let found = db.query_single_readonly(&run).await.ok()?;
    let row = found.rows.first()?;
    Some(json!({
        "run_id": cell_str(row, 0), "repo_id": cell_str(row, 1), "status": cell_str(row, 2), "issues_count": cell_i64(row, 3).unwrap_or(0),
        "sbom_count": cell_i64(row, 4).unwrap_or(0), "coverage_receipt": parse_json_cell(row, 5), "diff_summary": parse_json_cell(row, 6),
    }))
}

/// The answer for the person who approved the reading.
pub(super) fn answer(packages: usize, compared: Option<&Value>) -> Value {
    let Some(run) = compared else { return json!({ "packages": packages, "compared": false }) };
    let number = |value: Option<&Value>| value.and_then(Value::as_u64).unwrap_or(0);
    // Also what the list of issues has no room for.
    let issues = number(run.get("issues_count")) + number(run.pointer("/coverage_receipt/truncated_findings_count"));
    // Without a receipt nobody knows what the comparison left open.
    let waits = !run["coverage_receipt"].is_object() || super::unchecked_images::gaps(&run["coverage_receipt"], &[]).iter().any(|gap| gap["reason"] != "packages_unread");
    // A number that leaves out the packages without a list is no result yet.
    json!({ "packages": packages, "compared": !waits, "issues": issues })
}

pub(super) async fn write(db: &DbHandle, sql: &str) -> bool {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=each caller builds the text from quoted literals and fixed words
    match db.execute_code_security_dml(sql).await {
        Ok(_) => true,
        Err(reason) => {
            eprintln!("running software: not stored: {reason}");
            false
        }
    }
}

pub(super) struct Known {
    target: String,
    repo_id: String,
    digest: String,
    has_contents: bool,
    read_s: i64,
    tried_s: i64,
    failure: String,
    compared_with: String,
}

impl Known {
    /// A machine, a set or a web app whose list was stored just now.
    pub(super) fn of_resource(resource_id: &str, digest: String) -> Self {
        Self {
            target: format!("{RESOURCE}{}", resource_id.to_ascii_lowercase()),
            repo_id: String::from("running-service"),
            digest,
            has_contents: true,
            read_s: 0,
            tried_s: 0,
            failure: String::new(),
            compared_with: String::new(),
        }
    }
}

const KNOWN_SQL: &str = "SELECT target, repo_id, digest, contents <> '', COALESCE(EXTRACT(EPOCH FROM read_at)::bigint, 0), \
     COALESCE(EXTRACT(EPOCH FROM tried_at)::bigint, 0), failure, compared_with FROM code_security_software_inventory \
     ORDER BY read_at NULLS FIRST, tried_at NULLS FIRST, target";

async fn known(db: &DbHandle) -> Vec<Known> {
    let Ok(rows) = db.query_single_readonly(KNOWN_SQL).await else { return Vec::new() };
    let row = |row: &Vec<Option<String>>| Known {
        target: cell_str(row, 0),
        repo_id: cell_str(row, 1),
        digest: cell_str(row, 2),
        has_contents: cell_str(row, 3) == "t",
        read_s: cell_i64(row, 4).unwrap_or(0),
        tried_s: cell_i64(row, 5).unwrap_or(0),
        failure: cell_str(row, 6),
        compared_with: cell_str(row, 7),
    };
    rows.rows.iter().map(row).collect()
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Nothing,
    /// Only ask whether the tag still means the same image.
    AskDigest,
    Read,
}

/// A network or a permission is often opened after the installation. Then the image is read soon, without a click.
fn retry_after_s(failure: &str) -> i64 {
    match failure {
        "unreachable" | "registry_closed" => 900,
        "no_permission" | "sign_in" => 3_600,
        _ => RETRY_AFTER_S,
    }
}

fn next_step(of: &Known, now_s: i64) -> Step {
    if !of.target.starts_with("registry://") || (!of.failure.is_empty() && now_s - of.tried_s < retry_after_s(&of.failure)) {
        return Step::Nothing;
    }
    let age = now_s - of.read_s;
    if !of.has_contents || age >= READ_AGAIN_AFTER_S {
        Step::Read
    } else if !of.target.contains('@') && now_s - of.read_s.max(of.tried_s) >= DAY_S {
        Step::AskDigest
    } else {
        Step::Nothing
    }
}

/// Notes what runs now, takes over the images that earlier versions checked, and forgets what is gone.
async fn note_running(db: &DbHandle, running: &RunningImages) {
    let targets: BTreeSet<String> = running.targets();
    let targets: Vec<String> = targets.iter().map(|target| format!("({}, 'registry')", pg_quote_literal(target))).collect();
    for part in targets.chunks(500) {
        // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=each row holds one quoted literal and a fixed word
        let sql = format!(
            "INSERT INTO code_security_software_inventory (target, origin) VALUES {} ON CONFLICT (target) DO UPDATE SET last_running_at = NOW() \
             WHERE code_security_software_inventory.last_running_at < NOW() - INTERVAL '1 hour';",
            part.join(", ")
        );
        write(db, &sql).await;
    }
    let earlier = "INSERT INTO code_security_software_inventory (target, origin, repo_id, asked_for) \
         SELECT DISTINCT ON (image) image, 'registry', repo_id, TRUE FROM (SELECT coverage_receipt->>'image_target' AS image, repo_id, started_at \
           FROM code_security_scan_run WHERE coverage_receipt->>'image_target' LIKE 'registry://%' AND trigger_kind <> 'schedule') runs \
         ORDER BY image, started_at DESC ON CONFLICT (target) DO NOTHING;";
    write(db, earlier).await;
    if !running.read {
        return;
    }
    let machines = "UPDATE code_security_software_inventory SET last_running_at = NOW() WHERE target LIKE 'resource://%' \
         AND last_running_at < NOW() - INTERVAL '1 hour' AND EXISTS (SELECT 1 FROM ontology_resource r \
           WHERE r.id = split_part(substr(target, 12), '#', 1));";
    write(db, machines).await;
    // Only a result that nobody asked for goes away with its image.
    let gone = format!("SELECT target FROM code_security_software_inventory WHERE NOT asked_for AND last_running_at < NOW() - INTERVAL '{FORGET_AFTER_DAYS} days'");
    let results = format!("DELETE FROM code_security_scan_run WHERE trigger_kind = 'schedule' AND coverage_receipt->>'image_target' IN ({gone});");
    if write(db, &results).await {
        write(db, &format!("DELETE FROM code_security_software_inventory WHERE target IN ({gone});")).await;
    }
}

/// Reads one image. The answer is the reason when that failed.
async fn read_one(db: &DbHandle, repo_root: &Path, of: &Known, step: &Step) -> Option<&'static str> {
    let target = pg_quote_literal(&of.target);
    let unchanged = format!("UPDATE code_security_software_inventory SET tried_at = NOW(), failure = '' WHERE target = {target};");
    if *step == Step::AskDigest {
        match ask(repo_root, &["image-digest"], &of.target, PERSON_WAITS).await {
            Ok(digest) if digest == of.digest && !digest.is_empty() => {
                write(db, &unchanged).await;
                return None;
            }
            Ok(_) => {}
            Err(reason) => return Some(note_failure(db, of, &reason).await),
        }
    }
    // The same image under another name was read already.
    if let Some((_, digest)) = of.target.split_once('@').filter(|_| !of.has_contents) {
        let copy = format!(
            "UPDATE code_security_software_inventory SET (contents, digest, read_at) = (SELECT contents, digest, read_at \
             FROM code_security_software_inventory WHERE digest = {d} AND contents <> '' LIMIT 1), tried_at = NOW(), failure = '', compared_with = {again} \
             WHERE target = {target} AND EXISTS (SELECT 1 FROM code_security_software_inventory WHERE digest = {d} AND contents <> '') RETURNING target;",
            d = pg_quote_literal(digest),
            again = compare_again_sql("compared_with"),
        );
        if db.execute_code_security_dml(&copy).await.is_ok_and(|done| !done.rows.is_empty()) {
            return None;
        }
    }
    match read_software(repo_root, &of.target, WORKER_WAITS).await {
        Ok(contents) => {
            let sql = format!(
                "UPDATE code_security_software_inventory SET contents = {}, digest = {}, read_at = NOW(), tried_at = NOW(), failure = '', \
                 compared_with = {} WHERE target = {target};",
                pg_quote_literal(&contents),
                pg_quote_literal(&digest_of(&contents)),
                compare_again_sql("compared_with"),
            );
            write(db, &sql).await;
            None
        }
        Err(reason) => Some(note_failure(db, of, &reason).await),
    }
}

async fn note_failure(db: &DbHandle, of: &Known, reason: &str) -> &'static str {
    let code = failure_code(reason);
    eprintln!("running software: an image was not read: {code}: {}", reason.replace(['\r', '\n'], " ").chars().take(300).collect::<String>());
    let sql = format!(
        "UPDATE code_security_software_inventory SET tried_at = NOW(), failure = {} WHERE target = {};",
        pg_quote_literal(code),
        pg_quote_literal(&of.target)
    );
    write(db, &sql).await;
    code
}

/// Compares one stored list with the lists of this Console, unless its result is better already.
pub(super) async fn compare_one(db: &DbHandle, repo_root: &Path, of: &Known, lists: &Lists) -> Option<Value> {
    // Two callers must not store the same result twice.
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = ONE_AT_A_TIME.lock().await;
    let sql = format!("SELECT contents, compared_with FROM code_security_software_inventory WHERE target = {}", pg_quote_literal(&of.target));
    let rows = db.query_single_readonly(&sql).await.ok()?;
    let (contents, stored) = rows.rows.first().map(|row| (cell_str(row, 0), cell_str(row, 1))).filter(|(contents, _)| !contents.is_empty())?;
    match next(lists, &stored, now_epoch_s()) {
        Next::Compare => {}
        Next::Nothing => return newest_result(db, &of.target, &digest_of(&contents)).await,
        Next::Wait(_) => return None,
    }
    let target = Target { name: &of.target, repo_id: &of.repo_id, actor: IMAGE_SCHEDULE_ACTOR };
    match save_result(db, repo_root, &target, &contents).await {
        Ok(result) => {
            let done = format!(
                "UPDATE code_security_software_inventory SET compared_with = {} WHERE target = {} AND digest = {};",
                pg_quote_literal(&lists.text()),
                pg_quote_literal(&of.target),
                pg_quote_literal(&digest_of(&contents))
            );
            write(db, &done).await;
            Some(result)
        }
        Err(reason) => {
            eprintln!("running software: not compared: {}", reason.replace(['\r', '\n'], " "));
            None
        }
    }
}

/// One round: note what runs, read what is new, and keep the lists current. [`compare_waiting`] compares.
pub(super) async fn check_running_software(db: &DbHandle, repo_root: &Path, last_lists_try_s: &mut i64) {
    let running = super::running_images::load(db).await;
    note_running(db, &running).await;
    super::defender_software::take(db, repo_root).await;
    super::scale_sets::take(db, repo_root).await;
    let targets = known(db).await;
    if targets.is_empty() || resolve_fdai_code_analyzer_binary(repo_root).is_none() {
        return;
    }
    let started = Instant::now();
    let mut silent: HashMap<&str, u32> = HashMap::new();
    for of in &targets {
        let step = next_step(of, now_epoch_s());
        let host = registry_of(&of.target).map_or("", |(host, _)| host);
        if step != Step::Nothing && silent.get(host).is_none_or(|times| *times < SILENT_LIMIT) {
            if read_one(db, repo_root, of, &step).await == Some("unreachable") {
                *silent.entry(host).or_default() += 1;
            } else {
                silent.remove(host);
            }
        }
        if !works_here() || started.elapsed() > ROUND {
            break;
        }
    }
    let freshness = read_osv_db_freshness();
    if freshness["age_days"].as_i64() != Some(0) && now_epoch_s() - *last_lists_try_s >= LISTS_RETRY_S {
        *last_lists_try_s = now_epoch_s();
        if let Err(reason) = renew_lists(db, repo_root).await {
            eprintln!("running software: vulnerability lists not renewed: {reason}");
        }
    }
}

/// Compares everything whose packages or lists changed. Lists that an earlier result had and that are missing
/// here are downloaded first, because fewer lists must not replace that result.
pub(super) async fn compare_waiting(db: &DbHandle, repo_root: &Path) {
    let single = |of: &Known| super::scale_sets::instance_of(&of.target).is_none();
    let known: Vec<Known> = known(db).await.into_iter().filter(|of| of.has_contents && single(of)).collect();
    let mut missing = BTreeSet::new();
    let Some(lists) = Lists::here(repo_root) else {
        if !known.is_empty() {
            missing = super::one_worker::lists_in_results(db).await;
            missing.insert(String::from("npm"));
        }
        super::vulnerability_list::fetch_lists(repo_root, missing);
        return;
    };
    for of in &known {
        match next(&lists, &of.compared_with, now_epoch_s()) {
            Next::Nothing => {}
            Next::Compare => {
                compare_one(db, repo_root, of, &lists).await;
            }
            Next::Wait(names) => missing.extend(names),
        }
        if !works_here() {
            return;
        }
    }
    super::vulnerability_list::fetch_lists(repo_root, missing);
}

/// The name of a target for people: the image, or the machine or web app.
pub(crate) fn target_name(target: &str) -> String {
    match target.strip_prefix("resource://") {
        Some(id) => id.trim_end_matches(super::defender_software::MARK).rsplit('/').next().unwrap_or(id).to_owned(),
        None => target.strip_prefix("registry://").unwrap_or(target).to_owned(),
    }
}

/// What is known about each target: `(target, read at, tried at, reason of the last failure)`.
pub(crate) async fn states(db: &DbHandle) -> HashMap<String, Value> {
    const SQL: &str = "SELECT target, origin, contents <> '', compared_with, failure, \
         COALESCE(to_char(read_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
         COALESCE(to_char(tried_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
         COALESCE(EXTRACT(EPOCH FROM read_at)::bigint, 0) FROM code_security_software_inventory";
    let Ok(rows) = db.query_single_readonly(SQL).await else { return HashMap::new() };
    let state = |row: &Vec<Option<String>>| {
        let yes = |at: usize| cell_str(row, at) == "t";
        let state = json!({
            "origin": cell_str(row, 1), "read": yes(2), "compared": is_compared(&cell_str(row, 3)), "failure": cell_str(row, 4),
            "read_at": cell_str(row, 5), "tried_at": cell_str(row, 6), "read_s": cell_i64(row, 7),
        });
        (cell_str(row, 0), state)
    };
    rows.rows.iter().map(state).collect()
}

/// Starts the worker beside the one for repositories, so that a long scan of source code never holds it up.
pub(super) fn spawn_worker(repo_root: PathBuf, db: DbHandle) {
    super::one_worker::spawn(db.clone());
    let (compare_root, compare_db) = (repo_root.clone(), db.clone());
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(COMPARE_EVERY);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if works_here() {
                compare_waiting(&compare_db, &compare_root).await;
            }
        }
    });
    tokio::spawn(async move {
        let mut last_lists_try_s = 0;
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;
        loop {
            interval.tick().await;
            if works_here() {
                check_running_software(&db, &repo_root, &mut last_lists_try_s).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_243_200;

    fn image(target: &str, read_s: i64, tried_s: i64, failure: &str) -> Known {
        Known {
            target: target.to_owned(),
            repo_id: String::new(),
            digest: String::new(),
            has_contents: read_s > 0,
            read_s,
            tried_s,
            failure: failure.to_owned(),
            compared_with: String::new(),
        }
    }

    #[test]
    fn an_image_is_read_once_and_only_a_tag_is_asked_for_again() {
        let (tag, digest) = ("registry://reg.example/app:1", "registry://reg.example/app:1@sha256:00");
        assert_eq!(next_step(&image(tag, 0, 0, ""), NOW), Step::Read);
        assert_eq!(next_step(&image(tag, NOW - 3_600, NOW - 3_600, ""), NOW), Step::Nothing);
        assert_eq!(next_step(&image(tag, NOW - 2 * DAY_S, NOW - 2 * DAY_S, ""), NOW), Step::AskDigest);
        assert_eq!(next_step(&image(tag, NOW - 2 * DAY_S, NOW - 3_600, ""), NOW), Step::Nothing, "asked an hour ago");
        assert_eq!(next_step(&image(digest, NOW - 2 * DAY_S, 0, ""), NOW), Step::Nothing);
        assert_eq!(next_step(&image(digest, NOW - 31 * DAY_S, 0, ""), NOW), Step::Read);
        assert_eq!(next_step(&image(tag, 0, NOW - 3_600, "not_readable"), NOW), Step::Nothing, "just failed");
        assert_eq!(next_step(&image(tag, 0, NOW - 3_600, "no_permission"), NOW), Step::Read, "the role may be there now");
        assert_eq!(next_step(&image(tag, 0, NOW - 600, "unreachable"), NOW), Step::Nothing);
        assert_eq!(next_step(&image(tag, 0, NOW - 900, "unreachable"), NOW), Step::Read, "the firewall may be open now");
        assert_eq!(next_step(&image(tag, 0, NOW - 7 * 3_600, "not_readable"), NOW), Step::Read);
        assert_eq!(next_step(&image("resource:///subscriptions/a", 0, 0, ""), NOW), Step::Nothing);
    }

    #[test]
    fn nothing_found_without_the_list_of_the_packages_is_no_result() {
        let run = |issues: u64, limit: &str| json!({ "issues_count": issues, "coverage_receipt": { "truncated_findings_count": 2, "osv_db": { "total_advisories": 9 },
            "analyzer_coverage_limits": [{ "descriptor": { "id": limit }, "message": { "text": "" } }] } });
        assert_eq!(answer(5, Some(&run(3, "x"))), json!({ "packages": 5, "compared": true, "issues": 5 }));
        assert_eq!(answer(5, Some(&run(4, "image.osv_ecosystem_missing.ubuntu")))["compared"], false, "four of a machine without its own list");
        assert_eq!(answer(5, Some(&run(0, "image.osv_release_missing")))["compared"], false);
        assert_eq!(answer(5, Some(&json!({ "issues_count": 0 })))["compared"], false, "a result without a receipt");
        assert_eq!(answer(5, None)["compared"], false);
    }

    #[test]
    fn a_target_is_named_as_people_know_it() {
        assert_eq!(target_name("registry://reg.example/app:1"), "reg.example/app:1");
        assert_eq!(target_name("resource://scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-1#defender"), "vm-1");
    }

    #[test]
    fn every_failure_has_a_reason_that_a_person_can_act_on() {
        for (reason, code) in [
            ("image_scan_failed:error: container image scan failed: registry_http_failed:curl: (22) The requested URL returned error: 401", "no_permission"),
            ("the registry refused to be read (HTTP 401)", "no_permission"),
            ("the registry is closed to this network", "registry_closed"),
            ("registry_http_failed:curl: (22) The requested URL returned error: 404", "not_found"),
            ("registry_http_failed:curl: (7) Failed to connect: Connection refused", "unreachable"),
            ("registry_http_failed:curl: (6) Could not resolve host: a", "unreachable"),
            ("registry_http_failed:curl: (28) Failed to connect to a port 443 after 10001 ms: Timeout was reached", "unreachable"),
            ("registry_http_failed:curl: (28) Connection timed out after 10001 milliseconds", "unreachable"),
            ("registry_http_failed:curl: (28) Connection timeout after 15001 ms", "unreachable"),
            ("registry_http_failed:curl: (28) Operation timed out after 300000 milliseconds with 5 bytes received", "timeout"),
            ("image_scan_timeout", "timeout"),
            ("the image reader is not isolated: x", "isolation"),
            ("registry_response_exceeds_max_bytes:9", "too_large"),
            ("image_reader_ended:signal: 31", "not_readable"),
        ] {
            assert_eq!(failure_code(reason), code, "{reason}");
        }
    }

    #[test]
    fn the_registry_and_the_repository_come_from_every_form_of_a_name() {
        let want = Some(("reg.azurecr.io", "team/app"));
        for name in ["team/app", "team/app:1", "team/app@sha256:00", "team/app:1@sha256:00"] {
            assert_eq!(registry_of(&format!("registry://reg.azurecr.io/{name}")), want);
        }
        assert_eq!(registry_of("/images/app.tar"), None);
    }
}
