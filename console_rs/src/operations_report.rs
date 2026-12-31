// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The operations report of the Console: one investigation of Core becomes one set of facts, and Excel, PDF
//! and PowerPoint are written from it together. Nothing is written to a disk or a database and no other
//! service is asked. The facts of a preview stay in memory for a short time, so that the files a person
//! downloads show the numbers of the preview.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use fdai_domain_core::subscription_security_shield::breach_investigation::{ActorKind, InvestigationReport};
use fdai_report_studio::figures::Derived;
use fdai_report_studio::model::{Audience, Locale, ReportBundle};
use fdai_report_studio::{consistency, live, mask, pdf, pptx, validate, xlsx, StudioError};
use serde_json::{json, Value};

use crate::db::DbHandle;
use crate::directory_search::{names_of, Named};
use crate::domains::operations::{core_client, core_document, CoreServiceTokens, CoreUnavailable};

/// Names this report among the reports that can be mailed on a schedule.
pub const REPORT_ID: &str = "operations-security-live";
const CORE_INVESTIGATION: &str = "/api/v1/mandatory-monitoring/investigation";
const CORE_STEPS: &str = "/api/v1/mandatory-monitoring/investigation/steps";
const CORE_REPORTED: &str = "/api/v1/mandatory-monitoring/investigation/reported";
const DAY: i64 = 86_400;
/// Longest period of one report.
const MAX_DAYS: i64 = 366;
const KEEP: Duration = Duration::from_secs(20 * 60);
const KEPT: usize = 6;
/// A report does not wait longer for names, and does not ask for more of them.
const LOOKUP_TIME: Duration = Duration::from_secs(8);
const MAX_LOOKUPS: usize = 300;

/// What a person chose for the report.
#[derive(Clone, Debug)]
pub struct Choice {
    pub locale: Locale,
    pub audience: Audience,
    /// First day and last day as `(year-month-day)` counted from 1970, or the last N days.
    pub period: Period,
    /// Azure subscription IDs; empty means every subscription.
    pub subscriptions: BTreeSet<String>,
    pub hide_names: bool,
    /// Minutes east of UTC, with the label that is printed beside a time.
    pub offset: (i32, &'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    LastDays(i64),
    Between { first_day: i64, last_day: i64 },
}

impl Period {
    /// `24h`, `7d`, `30d` or `90d`, or two dates.
    ///
    /// # Errors
    /// Names the wrong field.
    pub fn parse(window: Option<&str>, from: Option<&str>, to: Option<&str>) -> Result<Self, &'static str> {
        if let (Some(from), Some(to)) = (from, to) {
            let first_day = day(from).ok_or("invalid_from")?;
            let last_day = day(to).ok_or("invalid_to")?;
            if last_day < first_day || last_day - first_day >= MAX_DAYS {
                return Err("invalid_period");
            }
            return Ok(Self::Between { first_day, last_day });
        }
        match window.unwrap_or("30d") {
            "24h" => Ok(Self::LastDays(1)),
            "7d" => Ok(Self::LastDays(7)),
            "30d" => Ok(Self::LastDays(30)),
            "90d" => Ok(Self::LastDays(90)),
            _ => Err("invalid_window"),
        }
    }

    /// Start and end (not included) in Unix seconds.
    fn bounds(self, now: i64, offset_s: i64) -> (i64, i64) {
        match self {
            Self::LastDays(n) => (((now + offset_s).div_euclid(DAY) - n) * DAY - offset_s, now + 1),
            Self::Between { first_day, last_day } => (first_day * DAY - offset_s, ((last_day + 1) * DAY - offset_s).min(now + 1)),
        }
    }
}

/// Days since 1970 of `YYYY-MM-DD`.
fn day(raw: &str) -> Option<i64> {
    let mut it = raw.trim().splitn(3, '-').map(|v| v.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let longest = match m {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(2000..=2100).contains(&y) || !(1..=longest).contains(&d) {
        return None;
    }
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    Some(y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + d - 1 - 719_468)
}

/// Why there is no report.
#[derive(Debug)]
pub enum Failure {
    /// Core has no investigation for this person or this version.
    Core(CoreUnavailable),
    /// The chosen period has not begun.
    Period,
    Busy,
    Studio(StudioError),
}

impl Failure {
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Core(c) => c.code(),
            Self::Period => "period_in_the_future",
            Self::Busy => "report_busy",
            Self::Studio(StudioError::Facts(_)) => "report_facts_differ",
            Self::Studio(StudioError::Mismatch(_)) => "report_files_differ",
            Self::Studio(StudioError::Render(_)) => "report_not_made",
        }
    }
}

impl From<StudioError> for Failure {
    fn from(e: StudioError) -> Self {
        Self::Studio(e)
    }
}

/// The three files of one report.
pub struct Files {
    pub xlsx: Vec<u8>,
    pub pdf: Vec<u8>,
    pub pptx: Vec<u8>,
}

/// The facts of one report, and its files once they were asked for.
pub struct Report {
    pub key: String,
    entered: BTreeMap<String, live::Entered>,
    bundle: ReportBundle,
    figures: Derived,
    /// Kept only to prove that no hidden name is left in the shared edition.
    named: Option<ReportBundle>,
    dropped: usize,
    files: tokio::sync::OnceCell<Files>,
}

impl Report {
    #[must_use]
    pub fn id(&self) -> &str {
        &self.bundle.meta.report_id
    }

    /// What the screen shows. It is the data that the PDF is drawn from.
    #[must_use]
    pub fn preview(&self) -> Value {
        json!({
            "key": self.key,
            "report_id": self.id(),
            "names_hidden": self.bundle.meta.masked,
            "sentences_left_out": self.dropped,
            "compared": self.bundle.previous.is_some(),
            "entered": self.entered,
            "report": pdf::data(&self.bundle, &self.figures),
        })
    }

    /// All three files, made together once and compared with each other.
    ///
    /// # Errors
    /// Fails when a file cannot be made, when the files differ, or when a hidden name is still readable.
    pub async fn files(self: &Arc<Self>) -> Result<&Files, Failure> {
        static TURN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
        self.files
            .get_or_try_init(|| async {
                let _turn = tokio::time::timeout(Duration::from_secs(20), TURN.acquire()).await.ok().and_then(Result::ok).ok_or(Failure::Busy)?;
                let me = Arc::clone(self);
                tokio::task::spawn_blocking(move || me.write())
                    .await
                    .map_err(|e| Failure::Studio(StudioError::Render(e.to_string())))?
            })
            .await
    }

    fn write(&self) -> Result<Files, Failure> {
        let (b, d) = (&self.bundle, &self.figures);
        let (sheets, slides, page) = std::thread::scope(|s| {
            let sheets = s.spawn(|| xlsx::render(b, d));
            let slides = s.spawn(|| pptx::render(b, d));
            let assets = pdf::files(b, d).map(|v| {
                v.into_iter().map(|(path, bytes)| crate::pdf_engine::VirtualAsset { path: path.into(), bytes }).collect::<Vec<_>>()
            });
            let page = assets.and_then(|a| crate::pdf_engine::compile_typst_to_pdf(pdf::TEMPLATE, &a).map_err(StudioError::Render));
            let lost = |_| Err(StudioError::Render("a writer stopped".into()));
            (sheets.join().unwrap_or_else(lost), slides.join().unwrap_or_else(lost), page)
        });
        let files = Files { xlsx: sheets?, pdf: page?, pptx: slides? };
        consistency::check(b, d, &files.xlsx, &files.pdf, &files.pptx)?;
        if let Some(named) = &self.named {
            let text = consistency::seen_text(&files.xlsx, &files.pdf, &files.pptx)?;
            let left = mask::leaks(named, &text);
            if !left.is_empty() {
                return Err(StudioError::Mismatch(vec![format!("{} names could not be hidden", left.len())]).into());
            }
        }
        Ok(files)
    }
}

/// Makes the facts of a report from an investigation.
///
/// # Errors
/// Fails when the period lies ahead or when the facts contradict each other.
pub fn build(r: &InvestigationReport, c: &Choice, names: BTreeMap<String, String>, people: Option<BTreeMap<String, String>>, now: i64) -> Result<Report, Failure> {
    let offset_s = i64::from(c.offset.0) * 60;
    let (from, to) = c.period.bounds(now, offset_s);
    if from >= to {
        return Err(Failure::Period);
    }
    let options = live::Options {
        locale: c.locale,
        audience: c.audience,
        organization: String::new(),
        from,
        to,
        subscriptions: c.subscriptions.clone(),
        names,
        people,
        generated_at: now,
        utc_offset_minutes: c.offset.0,
        utc_offset_label: c.offset.1.into(),
    };
    let mut bundle = live::bundle(r, &options);
    // The edition for sharing names nobody, so it has nothing to enter either.
    let entered = if c.hide_names { BTreeMap::new() } else { live::entered(r, &options) };
    let dropped = validate::validate(&mut bundle)?.dropped.len();
    let named = c.hide_names.then(|| bundle.clone());
    if c.hide_names {
        bundle = mask::mask(&bundle)?;
    }
    let figures = Derived::new(&bundle);
    let facts = pdf::data_file(&bundle, &figures)?;
    let key = crate::domains::evidence::wef_vector_pdf::sha256_hex(&facts).chars().take(32).collect();
    Ok(Report { key, entered, bundle, figures, named, dropped, files: tokio::sync::OnceCell::new() })
}

/// For whom the investigation is read.
#[derive(Clone, Copy, Debug, Default)]
pub enum Reader<'a> {
    /// The sign-in of the person who asks. Core refuses a missing one.
    Person(Option<&'a str>),
    /// A schedule that an approver made. Core knows the Console by the token of the installation.
    #[default]
    Schedule,
}

/// The investigation as Core holds it now.
///
/// # Errors
/// Says why Core gave none.
pub async fn investigation(operator_url: &str, by: Reader<'_>) -> Result<InvestigationReport, Failure> {
    let core = core_client(operator_url).ok_or(Failure::Core(CoreUnavailable::NotConfigured))?;
    let tokens = CoreServiceTokens::from_env();
    let answer = match by {
        // Without the service token, so Core itself decides whether this person may read the cases.
        Reader::Person(auth) => core.get_json(CORE_INVESTIGATION, auth).await,
        Reader::Schedule => {
            let [internal, operator] = tokens.headers();
            core.get_json_with_headers(CORE_INVESTIGATION, None, &[internal, operator, fdai_http_runtime::SCHEDULED_REPORT]).await
        }
    };
    let body = core_document(answer, "cases").map_err(Failure::Core)?;
    serde_json::from_value(body).map_err(|_| Failure::Core(CoreUnavailable::InvalidResponse))
}

/// Names of the accounts and apps that the records hold by ID only, from the same place as on the access
/// rights screen. `None` for the edition without names: nothing is looked up that is hidden again.
/// The names stay in memory. An ID without an answer stays an ID.
pub(crate) async fn people(trust_easy_auth: bool, r: &InvestigationReport, c: &Choice) -> Option<BTreeMap<String, String>> {
    if c.hide_names {
        return None;
    }
    let ids: Vec<(String, String)> = live::nameless(r)
        .into_iter()
        .take(MAX_LOOKUPS)
        .flat_map(|(id, kind)| {
            let places: &[&str] = match kind {
                ActorKind::User => &["User"],
                ActorKind::Application => &["ServicePrincipal"],
                ActorKind::AzureService => &[],
                ActorKind::Unknown => &["User", "ServicePrincipal", "Group"],
            };
            places.iter().map(move |p| (id.clone(), (*p).to_string()))
        })
        .collect();
    if ids.is_empty() {
        return Some(BTreeMap::new());
    }
    let found = tokio::time::timeout(LOOKUP_TIME, names_of(trust_easy_auth, &ids)).await.unwrap_or_default();
    Some(found.names.iter().filter_map(|(id, n)| Some((id.clone(), shown_name(id, n)?))).collect())
}

/// An email is unique. Several apps can have one name, and an app can carry the name of a person, so the
/// start of the ID stays beside every other name.
fn shown_name(id: &str, n: &Named) -> Option<String> {
    if !n.sign_in.is_empty() {
        return Some(n.sign_in.clone());
    }
    let name: String = n.name.chars().filter(|c| !c.is_control()).take(80).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| format!("{name} ({})", id.chars().take(8).collect::<String>()))
}

/// Tells Core to compare the next report with the cases as they are now.
///
/// # Errors
/// Says why Core did not take it.
pub async fn keep_as_last_report(operator_url: &str, auth: Option<&str>) -> Result<(), Failure> {
    tell_core(operator_url, auth, CORE_REPORTED, json!({ "case_ids": [] })).await
}

/// Who does an action until when, and whether somebody says that it is done.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepEntry {
    pub case_id: String,
    pub step: String,
    pub owner: String,
    pub due_ms: Option<i64>,
    pub reported_done: bool,
}

/// Saves an entry in Core, which keeps it apart from what the records prove.
///
/// # Errors
/// Says why Core did not take it.
pub async fn enter_step(operator_url: &str, auth: Option<&str>, entry: &StepEntry) -> Result<(), Failure> {
    tell_core(operator_url, auth, CORE_STEPS, json!(entry)).await
}

async fn tell_core(operator_url: &str, auth: Option<&str>, path: &str, body: Value) -> Result<(), Failure> {
    let core = core_client(operator_url).ok_or(Failure::Core(CoreUnavailable::NotConfigured))?;
    let tokens = CoreServiceTokens::from_env();
    let answer = core.post_json_with_headers(path, body, auth, &tokens.headers()).await;
    match (answer.reachable, answer.status) {
        (false, _) => Err(Failure::Core(CoreUnavailable::Unreachable)),
        (true, 200..=299) => Ok(()),
        (true, 401 | 403) => Err(Failure::Core(CoreUnavailable::Refused)),
        (true, 404 | 405) => Err(Failure::Core(CoreUnavailable::Unsupported)),
        _ => Err(Failure::Core(CoreUnavailable::InvalidResponse)),
    }
}

/// Names of the roles that are given anywhere, by the ID of the role. Records name a role by this ID.
pub async fn role_names(db: &DbHandle) -> BTreeMap<String, String> {
    const P: &str = "properties->'properties'->'properties'";
    let sql = format!(
        "SELECT DISTINCT LOWER(substring({P}->>'roleDefinitionId' FROM '[^/]+$')), {P}#>>'{{fdaiObservedSettings,role_name}}' \
         FROM ontology_resource WHERE object_type = 'Resource' AND {} \
           AND {P}->>'roleDefinitionId' <> '' AND {P}#>>'{{fdaiObservedSettings,role_name}}' <> ''",
        crate::repos::resource_kinds::RIGHT_SQL
    );
    let read = db.query_single_readonly(&sql).await;
    let rows = read.iter().flat_map(|r| &r.rows);
    rows.map(|r| (crate::db::cell_str(r, 0), crate::db::cell_str(r, 1))).collect()
}

/// Names of the connected subscriptions by Azure ID, and the ID of each stored scope.
pub async fn subscription_names(db: &DbHandle) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let known = crate::repos::overview::fetch_subscription_names(db).await;
    let (mut names, mut scopes) = (BTreeMap::new(), BTreeMap::new());
    for s in known["subscriptions"].as_array().into_iter().flatten() {
        let Some(id) = s["id"].as_str() else { continue };
        if let Some(name) = s["name"].as_str() {
            names.insert(id.to_string(), name.to_string());
        }
        if let Some(scope) = s["scope"].as_str() {
            scopes.insert(scope.to_string(), id.to_string());
        }
    }
    (names, scopes)
}

type Kept = Vec<(Instant, String, Arc<Report>)>;

fn kept() -> std::sync::MutexGuard<'static, Kept> {
    static KEPT_REPORTS: OnceLock<Mutex<Kept>> = OnceLock::new();
    KEPT_REPORTS.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps a report for the downloads of the person who made it.
pub fn remember(who: &str, r: &Arc<Report>) {
    let mut v = kept();
    v.retain(|(at, _, old)| at.elapsed() < KEEP && old.key != r.key);
    if v.len() >= KEPT {
        v.remove(0);
    }
    v.push((Instant::now(), who.to_string(), Arc::clone(r)));
}

/// What a preview was made from, for a download that another Console answers. Core keeps reading, so the
/// facts of a moment later give another report.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Sources {
    pub found: InvestigationReport,
    pub names: BTreeMap<String, String>,
    pub people: Option<BTreeMap<String, String>>,
    pub made_at: i64,
}

const SHARED: &str = "operations-report";

/// Only the person who saw the preview has both parts.
fn seal_of(who: &str, key: &str) -> String {
    crate::domains::evidence::wef_vector_pdf::sha256_hex(format!("{key}\n{who}").as_bytes())
}

/// Lays the sources of a preview down for the other Consoles: encrypted, and only as long as a preview is kept.
pub async fn share(db: &DbHandle, who: &str, r: &Report, s: &Sources) {
    crate::repos::chat::share_sealed(db, SHARED, &seal_of(who, &r.key), s, KEEP.as_secs()).await;
}

/// The report of a preview that another Console showed to this person.
pub async fn shared(db: &DbHandle, who: &str, key: &str, c: &Choice) -> Option<Arc<Report>> {
    let s: Sources = crate::repos::chat::read_sealed(db, SHARED, &seal_of(who, key)).await?;
    let r = Arc::new(build(&s.found, c, s.names, s.people, s.made_at).ok().filter(|r| r.key == key)?);
    remember(who, &r);
    Some(r)
}

#[must_use]
pub fn recall(who: &str, key: &str) -> Option<Arc<Report>> {
    kept().iter().find(|(at, w, r)| at.elapsed() < KEEP && w == who && r.key == key).map(|(_, _, r)| Arc::clone(r))
}

#[cfg(test)]
#[path = "operations_report_tests.rs"]
mod tests;
