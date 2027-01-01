// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Finds people and groups by a part of the name or the email, for the fields that ask for a person.
//!
//! Two sources answer together:
//! - Microsoft Entra ID through Microsoft Graph, with the Console identity, or the `az login` session on
//!   a local console. It needs `User.ReadBasic.All` for people, `Group.ReadBasic.All` for groups,
//!   and `Application.Read.All` for the names of applications and managed identities.
//! - The people that the access records of this console already name. They are found without any
//!   directory permission.
//!
//! What a search finds is never written to the database or a log. Without the directory the caller gets
//! the reason, and an email or an object ID can still be typed.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use axum::{
    extract::{Query, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    access_gate::is_gate_enforced,
    account_profile::{active_endpoints, bearer_for, get_answer, is_uuid, post_question, ProfileCredential, TtlCache},
    db::DbHandle,
    AppState,
};

pub(crate) const URL: &str = "/api/v1/settings/iam/directory";
const MIN_CHARS: usize = 2;
const MAX_CHARS: usize = 120;
const MAX_ITEMS: usize = 25;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_KNOWN: usize = 1000;
/// A directory of up to this many people is also searched in the middle of a word, which Microsoft
/// Graph cannot do.
const SMALL_DIRECTORY: usize = 999;
const WAIT: Duration = Duration::from_secs(5);
const DENIED_TTL: Duration = Duration::from_secs(5 * 60);
const SMALL_TTL: Duration = Duration::from_secs(2 * 60);
const PERSON_FIELDS: &str = "$select=id,displayName,givenName,surname,mail,userPrincipalName";
const GROUP_FIELDS: &str = "$select=id,displayName,mail,securityEnabled";

/// Refusals, so that every key press does not repeat a request that cannot work yet.
static DENIED: LazyLock<TtlCache<()>> = LazyLock::new(TtlCache::new);
/// All people of a small directory, in memory only. `None` remembers that the directory is large.
static SMALL: LazyLock<TtlCache<Vec<Found>>> = LazyLock::new(TtlCache::new);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Found {
    id: String,
    name: String,
    /// "surname given-name", when the directory keeps both parts.
    parts: String,
    mail: String,
    upn: String,
    group: bool,
    security: bool,
    directory: bool,
    /// The ID of an existing role record, when it is not the object ID.
    recorded_as: String,
}

impl Found {
    fn guest(&self) -> bool {
        self.upn.to_ascii_uppercase().contains("#EXT#")
    }

    /// The address that people know. The sign-in name of a guest is no address.
    fn email(&self) -> &str {
        if !self.mail.is_empty() {
            &self.mail
        } else if self.upn.contains('@') && !self.guest() {
            &self.upn
        } else {
            ""
        }
    }

    fn is(&self, id: &str) -> bool {
        !id.is_empty() && [&self.id, &self.mail, &self.upn].iter().any(|own| own.eq_ignore_ascii_case(id))
    }

    fn matches(&self, q: &str) -> bool {
        let q = q.to_lowercase();
        let all = format!("{} {} {} {} {}", self.name, self.parts, self.mail, self.upn, self.id).to_lowercase();
        let squeeze = |text: &str| text.split_whitespace().collect::<String>().to_lowercase();
        words(&q).all(|word| all.contains(word))
            || squeeze(&self.name).contains(&squeeze(&q))
            || squeeze(&self.parts).contains(&squeeze(&q))
    }

    /// Lower comes first: the exact address or name, then the start of one, then the rest.
    fn rank(&self, q: &str) -> u8 {
        let starts = |text: &str| text.to_lowercase().starts_with(&q.to_lowercase());
        if self.is(q) {
            0
        } else if self.name.eq_ignore_ascii_case(q) {
            1
        } else if starts(&self.name) || starts(&self.mail) || starts(&self.upn) {
            2
        } else {
            3
        }
    }

    fn json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "email": self.email(),
            "has_mailbox": !self.mail.is_empty(),
            "sign_in_name": self.upn,
            "kind": if self.group { "group" } else { "user" },
            "guest": self.guest(),
            "security_group": self.group && self.security,
            "source": if self.directory { "directory" } else { "records" },
            "recorded_as": self.recorded_as,
        })
    }
}

fn words(q: &str) -> impl Iterator<Item = &str> {
    q.split(|c: char| c.is_whitespace() || c == ',').filter(|word| !word.is_empty())
}

/// Why a part of the directory gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Miss {
    /// No Azure sign-in or managed identity.
    SignedOut,
    /// Microsoft Graph refuses, because the permission is missing.
    Denied,
    /// The network, a timeout, or a busy service.
    Unreachable,
}

impl Miss {
    fn from_status(status: Option<StatusCode>) -> Self {
        match status {
            Some(StatusCode::FORBIDDEN) => Self::Denied,
            Some(StatusCode::UNAUTHORIZED) => Self::SignedOut,
            _ => Self::Unreachable,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::SignedOut => "signed_out",
            Self::Denied => "denied",
            Self::Unreachable => "unreachable",
        }
    }
}

type Rows = (Vec<Found>, bool);

struct Graph {
    base: String,
    bearer: String,
}

impl Graph {
    async fn connect(trust_easy_auth: bool) -> Result<Self, Miss> {
        let credential = if is_gate_enforced(trust_easy_auth) {
            ProfileCredential::ConsoleIdentity
        } else {
            ProfileCredential::LocalAzureCli
        };
        // The tests of this crate never call the real directory.
        if cfg!(test) {
            return Err(Miss::SignedOut);
        }
        let (graph, _) = active_endpoints();
        let bearer = bearer_for(graph, credential).await.ok_or(Miss::SignedOut)?;
        Ok(Self { base: graph.to_string(), bearer })
    }

    /// One page. The second part says whether the directory holds more.
    async fn page(&self, group: bool, query: &str) -> Result<Rows, Miss> {
        let kind = if group { "groups" } else { "users" };
        if DENIED.get(&format!("{}{kind}", self.base)).is_some() {
            return Err(Miss::Denied);
        }
        let url = format!("{}/v1.0/{kind}?{query}", self.base);
        let body = match get_answer(&url, &self.bearer, MAX_BYTES, WAIT).await {
            Ok(body) => body,
            // A text that Microsoft Graph cannot search for is found nowhere in it.
            Err(Some(StatusCode::BAD_REQUEST)) => return Ok((Vec::new(), false)),
            Err(status) => {
                let miss = Miss::from_status(status);
                if miss == Miss::Denied {
                    DENIED.put(&format!("{}{kind}", self.base), None, DENIED_TTL);
                }
                return Err(miss);
            }
        };
        let body: Value = serde_json::from_slice(&body).map_err(|_| Miss::Unreachable)?;
        let rows = body.get("value").and_then(Value::as_array).ok_or(Miss::Unreachable)?;
        let found = rows.iter().filter_map(|row| read(row, group)).collect();
        Ok((found, body.get("@odata.nextLink").is_some()))
    }

    async fn by_id(&self, id: &str, group: bool) -> Result<Option<Found>, Miss> {
        let fields = if group { GROUP_FIELDS } else { PERSON_FIELDS };
        let kind = if group { "groups" } else { "users" };
        let url = format!("{}/v1.0/{kind}/{id}?{fields}", self.base);
        match get_answer(&url, &self.bearer, MAX_BYTES, WAIT).await {
            Ok(body) => Ok(serde_json::from_slice(&body).ok().and_then(|row| read(&row, group))),
            Err(Some(StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST)) => Ok(None),
            Err(status) => {
                let miss = Miss::from_status(status);
                if miss == Miss::Denied {
                    note_refusal(if group { "Group.ReadBasic.All" } else { "User.ReadBasic.All" });
                }
                Err(miss)
            }
        }
    }

    async fn people(&self, q: &str) -> Result<Rows, Miss> {
        if is_uuid(q) {
            return Ok((self.by_id(q, false).await?.into_iter().collect(), false));
        }
        let by_word = format!(
            "{PERSON_FIELDS}&$count=true&$top={MAX_ITEMS}&$orderby=displayName&$search={}",
            // fdai-ignore: fdai-ql/ldap-injection reason=Microsoft Graph is no LDAP server, and search() removes quotes and encode() escapes the text
            encode(&search(q, &["displayName", "givenName", "surname", "mail", "userPrincipalName"]))
        );
        let filter = name_filter(q);
        let by_name = async {
            match &filter {
                Some(filter) => {
                    let query =
                        format!("{PERSON_FIELDS}&$count=true&$top={MAX_ITEMS}&$filter={}", encode(filter));
                    self.page(false, &query).await
                }
                None => Ok((Vec::new(), false)),
            }
        };
        let (by_word, by_name) = tokio::join!(self.page(false, &by_word), by_name);
        let (mut found, mut more) = by_word?;
        let (named, more_named) = by_name?;
        more |= more_named;
        for person in named {
            if !found.iter().any(|f| f.id == person.id) {
                found.push(person);
            }
        }
        if !more {
            for person in self.small_directory().await {
                if person.matches(q) && !found.iter().any(|f| f.id == person.id) {
                    found.push(person);
                }
            }
        }
        Ok((found, more))
    }

    /// Everybody in a small directory, or nobody when it is large.
    async fn small_directory(&self) -> Vec<Found> {
        if let Some(cached) = SMALL.get(&self.base) {
            return cached.unwrap_or_default();
        }
        let all = match self.page(false, &format!("{PERSON_FIELDS}&$top={SMALL_DIRECTORY}")).await {
            Ok((all, false)) => Some(all),
            Ok((_, true)) => None,
            Err(_) => return Vec::new(),
        };
        SMALL.put(&self.base, all.clone(), if all.is_some() { SMALL_TTL } else { DENIED_TTL });
        all.unwrap_or_default()
    }

    async fn groups(&self, q: &str) -> Result<Rows, Miss> {
        if is_uuid(q) {
            return Ok((self.by_id(q, true).await?.into_iter().collect(), false));
        }
        let query = format!(
            "{GROUP_FIELDS}&$count=true&$top={MAX_ITEMS}&$orderby=displayName&$search={}",
            // fdai-ignore: fdai-ql/ldap-injection reason=Microsoft Graph is no LDAP server, and search() removes quotes and encode() escapes the text
            encode(&search(q, &["displayName", "mail"]))
        );
        self.page(true, &query).await
    }
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn search(q: &str, fields: &[&str]) -> String {
    // The sign-in name of a guest has "#EXT#" in the middle, which the search does not accept.
    let q: String = q.chars().take_while(|c| *c != '#').filter(|c| !matches!(c, '"' | '\\')).collect();
    fields.iter().map(|field| format!("\"{field}:{q}\"")).collect::<Vec<_>>().join(" OR ")
}

/// What the word search of Microsoft Graph misses: a full name whose two parts are kept apart, in either
/// order, and everybody of one mail domain.
fn name_filter(q: &str) -> Option<String> {
    let quote = |text: &str| format!("'{}'", text.replace('\'', "''"));
    let pair = |surname: &str, given: &str| {
        format!("(startswith(surname,{}) and startswith(givenName,{}))", quote(surname), quote(given))
    };
    if q.starts_with('@') && q.len() > 3 {
        return Some(format!("endswith(mail,{0}) or endswith(userPrincipalName,{0})", quote(q)));
    }
    if q.contains('@') {
        return None;
    }
    let words: Vec<&str> = words(q).collect();
    let options = match words.as_slice() {
        [first, second] => vec![pair(first, second), pair(second, first)],
        [name] if name.chars().all(|c| ('가'..='힣').contains(&c)) => {
            let letters: Vec<char> = name.chars().collect();
            let text = |part: &[char]| part.iter().collect::<String>();
            // A Korean surname has one letter, and two in a few families.
            [1, 2]
                .into_iter()
                .filter(|cut| (2..=5).contains(&letters.len()) && *cut < letters.len())
                .map(|cut| pair(&text(&letters[..cut]), &text(&letters[cut..])))
                .collect()
        }
        _ => Vec::new(),
    };
    (!options.is_empty()).then(|| options.join(" or "))
}

fn read(row: &Value, group: bool) -> Option<Found> {
    let text = |key: &str| {
        let value = row.get(key).and_then(Value::as_str).unwrap_or_default().trim();
        value.chars().filter(|c| !c.is_control()).take(200).collect::<String>()
    };
    let id = text("id");
    is_uuid(&id).then(|| Found {
        id,
        name: text("displayName"),
        parts: format!("{} {}", text("surname"), text("givenName")).trim().to_string(),
        mail: text("mail"),
        upn: text("userPrincipalName"),
        group,
        security: row.get("securityEnabled").and_then(Value::as_bool).unwrap_or(group),
        directory: true,
        recorded_as: String::new(),
    })
}

/// Everybody that the access records of this console name.
async fn recorded_people(db: &DbHandle) -> Vec<Found> {
    if !db.is_configured() {
        return Vec::new();
    }
    let sql = format!(
        "SELECT DISTINCT ON (lower(p.id)) p.id, COALESCE(p.name, ''), COALESCE(p.mail, ''), \
           COALESCE(value->>'principal_kind', '') = 'group' AND p.role, p.role \
         FROM state_kv CROSS JOIN LATERAL (VALUES \
           (value->>'subject_id', value->>'display_name', '', starts_with(key, 'settings:iam:user:')), \
           (value->>'requester_subject_id', value->>'requester_name', value->>'requester_username', false), \
           (value->>'target_subject_id', value->>'target_name', value->>'target_username', false), \
           (value->>'assignee_id', value->>'assignee_name', '', false), \
           (value->>'actor_subject_id', value->>'actor_name', '', false), \
           (value->>'assigned_by', value->>'assigned_by_name', '', false)) AS p(id, name, mail, role) \
         WHERE starts_with(key, 'settings:iam:') AND COALESCE(p.id, '') <> '' \
         ORDER BY lower(p.id), p.role DESC, (COALESCE(p.name, '') = ''), updated_at DESC \
         LIMIT {MAX_KNOWN}"
    );
    let Ok(rows) = db.query_single_readonly(&sql).await else {
        return Vec::new();
    };
    rows.rows
        .iter()
        .filter_map(|row| {
            let cell = |i: usize| row.get(i).cloned().flatten().unwrap_or_default();
            let (id, name, mail) = (cell(0), cell(1), cell(2));
            let yes = |i: usize| matches!(cell(i).as_str(), "t" | "true");
            crate::people_names::is_account(&id).then(|| Found {
                mail: if mail.is_empty() && id.contains('@') { id.clone() } else { mail },
                name: if name.eq_ignore_ascii_case(&id) { String::new() } else { name },
                group: yes(3),
                security: yes(3),
                recorded_as: if yes(4) { id.clone() } else { String::new() },
                id,
                ..Found::default()
            })
        })
        .collect()
}

/// Joins both sources. The directory knows the person better; the records know the ID in use.
fn join(mut found: Vec<Found>, recorded: Vec<Found>, q: &str) -> Vec<Found> {
    for known in recorded {
        match found.iter_mut().find(|f| f.is(&known.id)) {
            Some(same) => {
                if !known.recorded_as.is_empty() && !known.recorded_as.eq_ignore_ascii_case(&same.id) {
                    same.recorded_as = known.recorded_as;
                }
            }
            None if known.matches(q) => found.push(known),
            None => {}
        }
    }
    found.sort_by_cached_key(|f| (f.rank(q), f.name.to_lowercase(), f.email().to_lowercase()));
    found
}

/// Who an object ID stands for. Without a name the directory knows the object but may not name it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Named {
    pub name: String,
    pub sign_in: String,
    /// `User`, `Group`, `Application`, `ManagedIdentity`, `DELETED_APP`, or empty.
    pub kind: String,
}

/// The names behind object IDs, in lower case.
pub(crate) type Names = std::collections::HashMap<String, Named>;

/// What the directory said about some object IDs.
#[derive(Clone, Debug, Default)]
pub(crate) struct Asked {
    pub names: Names,
    /// IDs that the directory was asked for and does not hold.
    pub absent: std::collections::HashSet<String>,
    /// Why a part could not be read: `denied`, `signed_out`, or `unreachable`. Empty when all was read.
    pub why: &'static str,
    /// The read permissions that are missing for it.
    pub needs: Vec<&'static str>,
}

/// Microsoft Graph takes no more values in one filter and no more questions in one request.
const IDS_IN_FILTER: usize = 15;
const QUESTIONS: usize = 20;
const NAMES_TTL: Duration = Duration::from_secs(10 * 60);
static NAMES: LazyLock<TtlCache<Asked>> = LazyLock::new(TtlCache::new);

/// An app or a managed identity that was deleted. Entra ID keeps its name for 30 days.
pub(crate) const DELETED_APP: &str = "DeletedServicePrincipal";

/// Where the objects of one kind are, the fields to read, and the narrowest permission for them.
/// One question for all kinds (`getByIds`) would need `Directory.Read.All`, which reads far more.
fn home(kind: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match kind {
        "User" => Some(("users", "id,displayName,userPrincipalName,mail", "User.ReadBasic.All")),
        "Group" => Some(("groups", "id,displayName", "Group.ReadBasic.All")),
        "ServicePrincipal" => Some(("servicePrincipals", "id,displayName,servicePrincipalType", "Application.Read.All")),
        DELETED_APP => {
            Some(("directory/deletedItems/microsoft.graph.servicePrincipal", "id,displayName", "Application.Read.All"))
        }
        _ => None,
    }
}

/// Names of people, groups, applications, and managed identities, asked as `(object ID, kind)`.
/// They stay in memory for some minutes and are never stored.
pub(crate) async fn names_of(trust_easy_auth: bool, ids: &[(String, String)]) -> Asked {
    match Graph::connect(trust_easy_auth).await {
        Ok(graph) => {
            let asked = graph.names(ids).await;
            asked.needs.iter().copied().for_each(note_refusal);
            asked
        }
        Err(miss) => Asked { why: miss.word(), ..Asked::default() },
    }
}

impl Graph {
    async fn names(&self, ids: &[(String, String)]) -> Asked {
        let mut ids: Vec<(&str, String)> = ids
            .iter()
            .filter(|(id, kind)| is_uuid(id) && home(kind).is_some())
            .map(|(id, kind)| (kind.as_str(), id.to_ascii_lowercase()))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let key = format!("{}{}", self.base, crate::perf_http::short_content_hash(format!("{ids:?}").as_bytes()));
        if let Some(Some(known)) = NAMES.get(&key) {
            return known;
        }
        let questions: Vec<&[(&str, String)]> =
            ids.chunk_by(|a, b| a.0 == b.0).flat_map(|same| same.chunks(IDS_IN_FILTER)).collect();
        let mut all = Asked::default();
        for some in questions.chunks(QUESTIONS) {
            if let Err(miss) = self.batch(some, &mut all).await {
                all.why = miss.word();
                break;
            }
        }
        // A network fault may be over in a moment. A missing permission is asked again after some minutes.
        if all.why.is_empty() {
            NAMES.put(&key, Some(all.clone()), NAMES_TTL);
        } else if all.why == Miss::Denied.word() {
            NAMES.put(&key, Some(all.clone()), DENIED_TTL);
        }
        all
    }

    async fn batch(&self, questions: &[&[(&str, String)]], all: &mut Asked) -> Result<(), Miss> {
        let requests: Vec<Value> = questions
            .iter()
            .enumerate()
            .filter_map(|(i, ids)| {
                let (path, fields, _) = home(ids.first()?.0)?;
                let list = ids.iter().map(|(_, id)| format!("'{id}'")).collect::<Vec<_>>().join(",");
                Some(json!({ "id": i.to_string(), "method": "GET", "url": format!("/{path}?$select={fields}&$filter=id in ({list})") }))
            })
            .collect();
        let body = json!({ "requests": requests }).to_string().into_bytes();
        let body = post_question(&format!("{}/v1.0/$batch", self.base), &self.bearer, body, MAX_BYTES, WAIT).await;
        let body: Value = serde_json::from_slice(&body.map_err(Miss::from_status)?).map_err(|_| Miss::Unreachable)?;
        let answers = body.get("responses").and_then(Value::as_array).ok_or(Miss::Unreachable)?;
        for (i, ids) in questions.iter().enumerate() {
            let Some((kind, _)) = ids.first() else { continue };
            let answer = answers.iter().find(|a| a["id"].as_str() == Some(i.to_string().as_str()));
            let status = answer.and_then(|a| a["status"].as_u64()).and_then(|s| StatusCode::from_u16(s as u16).ok());
            // Microsoft Graph answers a question about one ID that it does not hold with "not found".
            let nothing = Vec::new();
            let is_none = status == Some(StatusCode::NOT_FOUND) && answer.is_some_and(|a| a["body"]["error"]["code"] == "Request_ResourceNotFound");
            let rows = if is_none { Some(&nothing) } else { answer.and_then(|a| a["body"]["value"].as_array()) };
            let status = if is_none { Some(StatusCode::OK) } else { status };
            let (Some(StatusCode::OK), Some(rows)) = (status, rows) else {
                let miss = Miss::from_status(status);
                if let (Miss::Denied, Some((_, _, need))) = (miss, home(kind)) {
                    if !all.needs.contains(&need) {
                        all.needs.push(need);
                    }
                }
                all.why = miss.word();
                continue;
            };
            let found: Names = rows.iter().filter_map(|row| named(row, kind)).collect();
            all.absent.extend(ids.iter().map(|(_, id)| id.clone()).filter(|id| !found.contains_key(id)));
            all.names.extend(found);
        }
        Ok(())
    }
}

tokio::task_local! {
    static REFUSED: Mutex<Vec<&'static str>>;
}

fn note_refusal(permission: &'static str) {
    let _ = REFUSED.try_with(|refused| {
        let mut refused = refused.lock().unwrap_or_else(PoisonError::into_inner);
        if !refused.contains(&permission) {
            refused.push(permission);
        }
    });
}

/// Does `work` and collects the read permissions that Microsoft Graph missed meanwhile.
pub(crate) async fn with_refusals<F: std::future::Future>(work: F) -> (F::Output, Vec<&'static str>) {
    REFUSED
        .scope(Mutex::default(), async {
            let done = work.await;
            (done, REFUSED.with(|refused| std::mem::take(&mut *refused.lock().unwrap_or_else(PoisonError::into_inner))))
        })
        .await
}

/// The object ID of the managed identity that asks Microsoft Graph. `None` on the computer of a person, whose
/// own sign-in gets no application permission.
pub(crate) async fn own_identity(trust_easy_auth: bool) -> Option<String> {
    if !is_gate_enforced(trust_easy_auth) {
        return None;
    }
    let graph = Graph::connect(trust_easy_auth).await.ok()?;
    claims_of(&graph.bearer)?["oid"].as_str().filter(|id| is_uuid(id)).map(String::from)
}

/// Accounts that certainly cannot sign in any more, by ID in lower case: `deleted` or `disabled`.
/// An account is left out when the directory did not answer, a permission is missing, or the directory
/// is not the one that people sign in with.
pub(crate) async fn closed_accounts(trust_easy_auth: bool, ids: &[String]) -> HashMap<String, &'static str> {
    let Ok(graph) = Graph::connect(trust_easy_auth).await else { return HashMap::new() };
    let accepted = std::env::var("FDAI_ENTRA_TENANT_ID").unwrap_or_default();
    if !is_token_of(&graph.bearer, &accepted) {
        return HashMap::new();
    }
    graph.closed(ids).await
}

/// What a token says. The token is our own, so nothing is verified here.
fn claims_of(bearer: &str) -> Option<Value> {
    use fdai_http_runtime::base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    let claims = bearer.split('.').nth(1).and_then(|part| URL_SAFE_NO_PAD.decode(part).ok())?;
    serde_json::from_slice(&claims).ok()
}

/// Whether Entra issued the token for this tenant.
fn is_token_of(bearer: &str, tenant: &str) -> bool {
    is_uuid(tenant.trim())
        && claims_of(bearer).is_some_and(|c| c["tid"].as_str().is_some_and(|tid| tid.eq_ignore_ascii_case(tenant.trim())))
}

impl Graph {
    async fn closed(&self, ids: &[String]) -> HashMap<String, &'static str> {
        let both: Vec<(String, String)> =
            ids.iter().flat_map(|id| ["User", "ServicePrincipal"].map(|kind| (id.clone(), kind.to_string()))).collect();
        let asked = self.names(&both).await;
        // An ID is gone only when it is neither a person nor an app, so both answers are needed.
        let mut closed: HashMap<String, &'static str> = HashMap::new();
        if asked.why.is_empty() {
            closed.extend(asked.absent.iter().filter(|id| !asked.names.contains_key(*id)).map(|id| (id.clone(), "deleted")));
        }
        let found: Vec<(&String, &str)> = asked
            .names
            .iter()
            .map(|(id, n)| (id, if n.kind == "User" { "users" } else { "servicePrincipals" }))
            .take(QUESTIONS)
            .collect();
        if found.is_empty() {
            return closed;
        }
        // `User.ReadBasic.All` does not show this field, so its refusal must not hide who is gone.
        let requests: Vec<Value> = found
            .iter()
            .map(|(id, path)| json!({ "id": id, "method": "GET", "url": format!("/{path}/{id}?$select=id,accountEnabled") }))
            .collect();
        let body = json!({ "requests": requests }).to_string().into_bytes();
        let answer = post_question(&format!("{}/v1.0/$batch", self.base), &self.bearer, body, MAX_BYTES, WAIT).await;
        let answer: Value = answer.ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
        for a in answer["responses"].as_array().into_iter().flatten() {
            if let (Some(id), Some(false)) = (a["id"].as_str(), a["body"]["accountEnabled"].as_bool()) {
                closed.insert(id.to_ascii_lowercase(), "disabled");
            }
        }
        closed
    }
}

fn named(row: &Value, asked: &str) -> Option<(String, Named)> {
    let found = read(row, false)?;
    let managed = row.get("servicePrincipalType").and_then(Value::as_str) == Some("ManagedIdentity");
    let kind = match asked {
        "ServicePrincipal" if managed => "ManagedIdentity",
        "ServicePrincipal" => "Application",
        other => other,
    };
    let sign_in = if kind == "User" { found.email().to_string() } else { String::new() };
    Some((found.id.to_ascii_lowercase(), Named { name: found.name, sign_in, kind: kind.into() }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SearchQuery {
    #[serde(default)]
    q: String,
    /// `person`, `group`, or both when it is missing.
    #[serde(default)]
    kind: String,
    /// Only who has a mail address.
    #[serde(default)]
    mail: bool,
}

pub(crate) async fn api_search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Response {
    let q = words(&query.q).collect::<Vec<_>>().join(" ");
    let length = q.chars().count();
    if !(MIN_CHARS..=MAX_CHARS).contains(&length) || q.chars().any(char::is_control) {
        return answer(json!({ "items": [], "more": false, "people": "not_asked", "groups": "not_asked" }));
    }
    let (want_people, want_groups) = (query.kind != "group", query.kind != "person");
    let (directory, recorded) = tokio::join!(
        async {
            let graph = Graph::connect(state.trust_easy_auth).await?;
            Ok(tokio::join!(
                async { if want_people { Some(graph.people(&q).await) } else { None } },
                async { if want_groups { Some(graph.groups(&q).await) } else { None } },
            ))
        },
        recorded_people(&state.db)
    );
    let (people, groups) = match directory {
        Ok(both) => both,
        Err(miss) => (want_people.then_some(Err(miss)), want_groups.then_some(Err(miss))),
    };
    let mut found = Vec::new();
    let mut more = false;
    let mut take = |part: Option<Result<Rows, Miss>>| match part {
        Some(Ok((rows, next))) => {
            found.extend(rows);
            more |= next;
            "ok"
        }
        Some(Err(miss)) => miss.word(),
        None => "not_asked",
    };
    let (people, groups) = (take(people), take(groups));
    let mut found = join(found, recorded, &q);
    found.retain(|f| if f.group { want_groups } else { want_people });
    if query.mail {
        found.retain(|f| !f.mail.is_empty());
    }
    more |= found.len() > MAX_ITEMS;
    found.truncate(MAX_ITEMS);
    answer(json!({
        "items": found.iter().map(Found::json).collect::<Vec<_>>(),
        "more": more,
        "people": people,
        "groups": groups,
    }))
}

fn answer(body: Value) -> Response {
    let mut response = Json(body).into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    response
}

/// The account ID, the email and the name for an ID that somebody chose. The names stay empty when
/// nobody knows them.
pub(crate) async fn named_account(state: &AppState, id: &str) -> (String, String, String) {
    let nobody = (id.to_string(), String::new(), String::new());
    if !is_uuid(id) {
        return nobody;
    }
    let found = match Graph::connect(state.trust_easy_auth).await {
        Ok(graph) => match graph.by_id(id, false).await {
            Ok(None) => graph.by_id(id, true).await.ok().flatten(),
            found => found.ok().flatten(),
        },
        Err(_) => None,
    };
    let found = match found {
        Some(found) => Some(found),
        None => recorded_people(&state.db).await.into_iter().find(|f| f.is(id)),
    };
    found.map_or(nobody, |f| (id.to_string(), f.email().to_string(), f.name.clone()))
}

/// The object ID, the email and the sign-in name of the same person, when the directory or a record tells them.
pub(crate) async fn other_names(state: &AppState, id: &str) -> Vec<String> {
    let asked = is_uuid(id) || crate::people_names::is_account(id);
    let directory = match Graph::connect(state.trust_easy_auth).await {
        Ok(graph) if asked => graph.by_id(&encode(id), false).await.ok().flatten(),
        _ => None,
    };
    let recorded = recorded_people(&state.db).await.into_iter().filter(|f| f.is(id));
    directory.into_iter().chain(recorded).filter(|f| !f.group).flat_map(|f| [f.id, f.mail, f.upn]).filter(|n| !n.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Request, routing::get, Router};

    fn id(n: u8) -> String {
        format!("00000000-0000-4000-8000-{n:012}")
    }

    fn person(n: u8, name: &str, parts: &str, mail: &str, upn: &str) -> Found {
        Found {
            id: id(n),
            name: name.into(),
            parts: parts.into(),
            mail: mail.into(),
            upn: upn.into(),
            directory: true,
            ..Found::default()
        }
    }

    #[test]
    fn a_part_of_the_name_or_the_email_is_enough() {
        let kim = person(1, "길동 김", "김 길동", "gildong.kim@example.com", "u1001@example.com");
        for q in ["김길동", "길동", "길동 김", "김 길동", "KIM@", "dong", "u1001", "example.com", "gildong.kim@example.com"] {
            assert!(kim.matches(q), "{q}");
        }
        for q in ["김길순", "park"] {
            assert!(!kim.matches(q), "{q}");
        }
    }

    #[test]
    fn a_guest_shows_the_address_of_the_guest() {
        let guest = person(2, "Lee", "", "", "lee_partner.example#EXT#@example.com");
        assert!(guest.guest());
        assert_eq!(guest.email(), "");
        assert_eq!(person(3, "Lee", "", "lee@partner.example", &guest.upn).email(), "lee@partner.example");
    }

    #[test]
    fn a_name_in_two_parts_is_asked_in_both_orders() {
        assert_eq!(
            name_filter("김길동").unwrap(),
            "(startswith(surname,'김') and startswith(givenName,'길동')) or (startswith(surname,'김길') and startswith(givenName,'동'))"
        );
        assert_eq!(
            name_filter("Pat O'Neil").unwrap(),
            "(startswith(surname,'Pat') and startswith(givenName,'O''Neil')) or (startswith(surname,'O''Neil') and startswith(givenName,'Pat'))"
        );
        assert_eq!(
            name_filter("@example.com").unwrap(),
            "endswith(mail,'@example.com') or endswith(userPrincipalName,'@example.com')"
        );
        assert_eq!(name_filter("kim"), None);
        assert_eq!(search("a\"b\\", &["mail"]), "\"mail:ab\"");
        assert_eq!(search("lee_partner.example#EXT#@example.com", &["mail"]), "\"mail:lee_partner.example\"");
    }

    #[test]
    fn records_and_directory_join_to_one_person() {
        let found = vec![person(1, "Kim", "", "kim@example.com", "k1@example.com")];
        let record = |id: &str, name: &str, role: bool| Found {
            id: id.into(),
            name: name.into(),
            mail: if id.contains('@') { id.into() } else { String::new() },
            recorded_as: if role { id.into() } else { String::new() },
            ..Found::default()
        };
        let recorded = vec![record("KIM@example.com", "Old", true), record("kimlee@example.com", "Kim Lee", false), record("park@example.com", "Park", true)];
        let all = join(found, recorded, "kim");
        assert_eq!(all.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Kim", "Kim Lee"]);
        assert_eq!(all[0].recorded_as, "KIM@example.com");
        assert_eq!((all[0].json()["source"].as_str(), all[1].json()["source"].as_str()), (Some("directory"), Some("records")));
    }

    async fn graph(app: Router) -> Graph {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Graph { base, bearer: "fixture-token".into() }
    }

    #[tokio::test]
    async fn a_small_directory_is_also_searched_inside_a_word() {
        let app = Router::new().route(
            "/v1.0/users",
            get(|request: Request| async move {
                assert_eq!(request.headers()["ConsistencyLevel"], "eventual");
                let all = request.uri().query().unwrap().contains("$top=999");
                let rows = if all {
                    vec![json!({ "id": id(1), "displayName": "김길동", "mail": null, "userPrincipalName": "kim@example.com" })]
                } else {
                    Vec::new()
                };
                Json(json!({ "value": rows }))
            }),
        );
        let graph = graph(app).await;
        let (found, more) = graph.people("길동").await.unwrap();
        assert_eq!((found.len(), found[0].name.as_str(), found[0].email(), more), (1, "김길동", "kim@example.com", false));
        assert!(graph.people("박").await.unwrap().0.is_empty());
    }

    #[tokio::test]
    async fn ids_get_a_name_a_kind_or_nothing() {
        use axum::routing::post;
        let app = Router::new().route(
            "/v1.0/$batch",
            post(|Json(asked): Json<Value>| async move {
                let answers: Vec<Value> = asked["requests"].as_array().unwrap().iter().map(|q| {
                    let url = q["url"].as_str().unwrap();
                    let (status, body) = if url.starts_with("/users?") {
                        assert_eq!(url.matches('\'').count(), 4);
                        (200, json!({ "value": [{ "id": id(1), "displayName": "Kim", "userPrincipalName": "kim@example.com" }] }))
                    } else if url.starts_with("/servicePrincipals?") {
                        (200, json!({ "value": [{ "id": id(2), "displayName": "id-shop", "servicePrincipalType": "ManagedIdentity" }] }))
                    } else {
                        (403, json!({ "error": { "code": "Authorization_RequestDenied" } }))
                    };
                    json!({ "id": q["id"], "status": status, "body": body })
                }).collect();
                Json(json!({ "responses": answers }))
            }),
        );
        let ask = |n: u8, kind: &str| (id(n), kind.to_string());
        let ids = [ask(1, "User"), ask(4, "User"), ask(2, "ServicePrincipal"), ask(3, "Group"), ask(1, "User"), ask(5, "ForeignGroup"), ("no id".into(), "User".into())];
        let asked = graph(app).await.names(&ids).await;
        let names = &asked.names;
        assert_eq!((names[&id(1)].name.as_str(), names[&id(1)].sign_in.as_str()), ("Kim", "kim@example.com"));
        assert_eq!((names[&id(2)].name.as_str(), names[&id(2)].kind.as_str()), ("id-shop", "ManagedIdentity"));
        // Only what the directory was allowed to answer counts as gone.
        assert_eq!(asked.absent.iter().collect::<Vec<_>>(), [&id(4)]);
        assert_eq!((asked.why, asked.needs), ("denied", vec!["Group.ReadBasic.All"]));
    }

    #[tokio::test]
    async fn a_deleted_app_has_a_name_and_an_id_that_nobody_holds_is_absent() {
        use axum::routing::post;
        let app = Router::new().route(
            "/v1.0/$batch",
            post(|Json(asked): Json<Value>| async move {
                let answers: Vec<Value> = asked["requests"].as_array().unwrap().iter().map(|q| {
                    let (status, body) = if q["url"].as_str().unwrap().starts_with("/directory/deletedItems/") {
                        (200, json!({ "value": [{ "id": id(21), "displayName": "old-job" }] }))
                    } else {
                        (404, json!({ "error": { "code": "Request_ResourceNotFound" } }))
                    };
                    json!({ "id": q["id"], "status": status, "body": body })
                }).collect();
                Json(json!({ "responses": answers }))
            }),
        );
        let asked = graph(app).await.names(&[(id(21), "ServicePrincipal".into()), (id(21), DELETED_APP.into())]).await;
        assert_eq!((asked.names[&id(21)].name.as_str(), asked.names[&id(21)].kind.as_str()), ("old-job", DELETED_APP));
        assert_eq!((asked.why, asked.absent.len()), ("", 1));
    }

    async fn closed_with(app_right: bool, state_right: bool) -> HashMap<String, &'static str> {
        use axum::routing::post;
        let app = Router::new().route(
            "/v1.0/$batch",
            post(move |Json(asked): Json<Value>| async move {
                let answers: Vec<Value> = asked["requests"].as_array().unwrap().iter().map(|q| {
                    let url = q["url"].as_str().unwrap();
                    let refused = (403, json!({ "error": { "code": "Authorization_RequestDenied" } }));
                    let person = |n: u8| json!({ "id": id(n), "displayName": format!("P{n}"), "userPrincipalName": format!("p{n}@example.com") });
                    let (status, body) = if url.contains("accountEnabled") {
                        if state_right { (200, json!({ "accountEnabled": !url.contains(&id(12)) })) } else { refused }
                    } else if url.starts_with("/users?") {
                        (200, json!({ "value": [person(11), person(12)] }))
                    } else if app_right {
                        (200, json!({ "value": [{ "id": id(13), "displayName": "job", "servicePrincipalType": "Application" }] }))
                    } else {
                        refused
                    };
                    json!({ "id": q["id"], "status": status, "body": body })
                }).collect();
                Json(json!({ "responses": answers }))
            }),
        );
        graph(app).await.closed(&[id(11), id(12), id(13), id(14), "local-azure-cli:p@example.com".into()]).await
    }

    #[tokio::test]
    async fn only_an_account_that_is_certainly_closed_is_called_closed() {
        assert_eq!(closed_with(true, true).await, HashMap::from([(id(12), "disabled"), (id(14), "deleted")]));
        assert_eq!(closed_with(true, false).await, HashMap::from([(id(14), "deleted")]));
        assert_eq!(closed_with(false, true).await, HashMap::from([(id(12), "disabled")]), "13 and 14 could be apps");
    }

    #[test]
    fn another_directory_says_nothing_about_who_is_gone() {
        use fdai_http_runtime::base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
        let token = format!("h.{}.s", URL_SAFE_NO_PAD.encode(json!({ "tid": id(1) }).to_string()));
        assert!(is_token_of(&token, &id(1)));
        assert!(!is_token_of(&token, &id(2)) && !is_token_of(&token, "") && !is_token_of("x", &id(1)));
    }

    #[tokio::test]
    async fn a_refusal_is_named_and_not_asked_again() {
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let app = Router::new().route(
            "/v1.0/groups",
            get(|| async {
                CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                StatusCode::FORBIDDEN
            }),
        );
        let graph = graph(app).await;
        assert_eq!(graph.groups("ops").await, Err(Miss::Denied));
        assert_eq!(graph.groups("ops team").await, Err(Miss::Denied));
        assert_eq!(CALLS.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(Miss::from_status(Some(StatusCode::TOO_MANY_REQUESTS)), Miss::Unreachable);
    }

    #[tokio::test]
    #[ignore = "needs a disposable PostgreSQL server (FDAI_VALIDATION_DATABASE_URL)"]
    async fn the_access_records_name_people_without_the_directory() {
        let graph = crate::repos::test_graph::TestGraph::create("directory_search", &[], &[]).await;
        graph
            .run(&format!(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz); \
                 INSERT INTO state_kv VALUES \
                 ('settings:iam:user:a', '{{\"subject_id\":\"kim@example.com\",\"display_name\":\"김운영\",\"principal_kind\":\"user\"}}', now()), \
                 ('settings:iam:user:b', '{{\"subject_id\":\"{0}\",\"display_name\":\"운영팀\",\"principal_kind\":\"group\",\"assigned_by\":\"{1}\",\"assigned_by_name\":\"이소유\"}}', now()), \
                 ('settings:iam:assignment:odin:primary', '{{\"agent\":\"Odin\",\"assignee_id\":\"sre-oncall\",\"assignee_name\":\"당직\"}}', now()), \
                 ('settings:iam:request:1', '{{\"requester_subject_id\":\"KIM@example.com\",\"requester_name\":\"옛 이름\"}}', now())",
                id(1), id(2)
            ))
            .await;
        let people = recorded_people(&graph.db).await;
        graph.remove().await;
        let mut seen: Vec<_> = people.iter().map(|f| (f.name.as_str(), f.group, !f.recorded_as.is_empty())).collect();
        seen.sort();
        assert_eq!(seen, [("김운영", false, true), ("운영팀", true, true), ("이소유", false, false)]);
    }
}
