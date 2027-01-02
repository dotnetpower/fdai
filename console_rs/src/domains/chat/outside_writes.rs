// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! An answer becomes an entry in a connected outside service, such as an issue in GitHub or a ticket in Jira.
//!
//! No model takes part. An Owner picked the tool for writing, the server puts the question and the answer
//! into a form with the inputs of the tool, and a person reads, changes and sends it. One form is one call:
//! it is recorded before it leaves and is never repeated by itself.

use super::answer_delivery::turn_of;
use super::outside_tools::{harmless, is_named, known_listing, remember, stands_in};
use super::planned_evidence::{asked_in_english, PlannedEvidence};
use super::planned_orders::{field, PlannedOrder};
use super::*;
use crate::domains::settings::{connected_for_chat, ConnectedServer};
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use crate::repos::operations::investigations::new_id;
use crate::repos::repository_documents::issues::{self, Made};
use crate::repos::repository_documents::Service;
use fdai_domain_core::conversation_grounding::outside_reads::kind_of;
use fdai_http_runtime::mcp_client::{call_tools, list_tools, Call, Listing, Problem, Reply, Tool};
use serde_json::Map;

const ENDPOINT: &str = "/api/v1/chat/outside-writes";
const MOST_TEXT: usize = 20_000;
const MOST_TITLE: usize = 200;
const MOST_ITEMS: usize = 20;
const MOST_FIELDS: usize = 16;
/// Inputs that take the question or the answer. A tool has at most one of each.
const TITLES: [&str; 3] = ["title", "summary", "subject"];
const TEXTS: [&str; 7] = ["body", "description", "content", "comment", "commentBody", "text", "message"];

/* ---------- The places ---------- */

/// One place that takes entries, with the tool that makes one there.
struct Place {
    name: String,
    /// The number of a connected server, or the id of a connected repository.
    slot: String,
    address: String,
    tool: Tool,
    way: Way,
}

enum Way {
    Server(ConnectedServer),
    Repository(issues::Target),
}

impl Place {
    fn of_server(server: ConnectedServer, tool: &Tool) -> Self {
        Self { name: server.name.clone(), slot: server.slot.to_string(), address: server.endpoint.address(), tool: tool.clone(), way: Way::Server(server) }
    }

    /// An issue at a connected repository. It needs no outside tool server.
    async fn of_repository(target: issues::Target) -> Result<Self, (String, &'static str)> {
        let input = target.inputs().await.map_err(|code| (target.name(), code))?;
        let title = if target.place.service == Service::AzureDevOps { "작업 항목 만들기" } else { "이슈 만들기" };
        // The form is checked again when it is sent, so this names only its shape.
        let tool = Tool { name: String::from("create_issue"), title: title.into(), description: String::new(), read_only: false, destructive: false, unsaid: false, suspicious: false, hash: String::from("repository-1"), input };
        Ok(Self { name: target.name(), slot: target.id.clone(), address: target.address(), tool, way: Way::Repository(target) })
    }

    async fn send(&self, arguments: Map<String, Value>) -> Outcome {
        let server = match &self.way {
            Way::Server(server) => server,
            Way::Repository(target) => {
                let html = arguments.get("description").and_then(Value::as_str).map(super::answer_delivery::markdown_as_html).unwrap_or_default();
                return match target.make(&arguments, &html).await {
                    Made::Done(link) => Outcome::Posted { link, words: String::new(), key: None },
                    Made::Refused(words) => Outcome::Refused(plain_words(&words, 300)),
                    Made::NotSent(code) => Outcome::NotSent(code.to_string()),
                    Made::Unknown => Outcome::Unknown,
                };
            }
        };
        let call = Call { tool: self.tool.name.clone(), hash: self.tool.hash.clone(), arguments, write: true };
        outcome_of(call_tools(&server.endpoint, server.token.as_deref(), &[call]).await)
    }
}

/* ---------- The form ---------- */

fn label(name: &str) -> (String, String) {
    let known = match name {
        "title" | "summary" | "subject" => ("제목", "Title"),
        "body" | "description" | "content" | "text" | "message" => ("본문", "Text"),
        "comment" | "commentBody" => ("댓글", "Comment"),
        "owner" => ("저장소 소유자 (조직이나 계정)", "Owner of the repository"),
        "repo" | "repository" => ("저장소 이름", "Repository"),
        "labels" | "tags" => ("라벨 (여러 개는 쉼표로)", "Labels (several with commas)"),
        "assignees" => ("담당자 (여러 명은 쉼표로)", "Assignees (several with commas)"),
        "issue_number" => ("이슈 번호", "Number of the issue"),
        "issueIdOrKey" => ("이슈 키", "Key of the issue"),
        "projectKey" | "project" => ("프로젝트 키", "Project key"),
        "issueTypeName" => ("이슈 유형", "Type of the issue"),
        "cloudId" => ("사이트 주소 (예: example.atlassian.net)", "Site (example.atlassian.net)"),
        "method" => ("할 일", "What to do"),
        other => return (other.to_string(), other.to_string()),
    };
    (known.0.to_string(), known.1.to_string())
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') && !name.starts_with("__")
}

fn required(tool: &Tool) -> Vec<&str> {
    tool.input["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

/// The first of these inputs that the tool has as a text.
fn input_of<'a>(tool: &Tool, names: &[&'a str]) -> Option<&'a str> {
    names.iter().copied().find(|name| kind_of(&tool.input["properties"][*name]) == Some("string"))
}

/// Whether the tool can be filled in by a person at all.
fn is_usable(tool: &Tool) -> bool {
    tool.input["properties"].as_object().is_some_and(|all| !all.is_empty())
        && required(tool).iter().all(|name| is_plain_name(name) && kind_of(&tool.input["properties"][*name]).is_some())
}

struct Draft<'a> {
    title: &'a str,
    text: &'a str,
    at: &'a str,
}

/// `kept` holds what was sent with this tool last time, such as the name of the repository.
fn form_of(place: &Place, draft: &Draft, kept: &Value, id: &str) -> Value {
    let (server, tool) = (&place.name, &place.tool);
    let must = required(tool);
    let (title, text) = (input_of(tool, &TITLES), input_of(tool, &TEXTS));
    let all = tool.input["properties"].as_object();
    let names = all.into_iter().flatten().map(|(name, _)| name.as_str()).filter(|name| is_plain_name(name));
    let mut names: Vec<&str> = names.filter(|name| kind_of(&tool.input["properties"][*name]).is_some()).collect();
    // What has to be filled in first, then the texts, then the rest as the server lists it.
    names.sort_by_key(|name| if Some(*name) == title { 2 } else if Some(*name) == text { 3 } else if must.contains(name) { 1 } else { 4 });
    let fields: Vec<Value> = names.into_iter().take(MOST_FIELDS).map(|name| {
        let about = &tool.input["properties"][name];
        let kind = kind_of(about).unwrap_or("string");
        let choices: Vec<&str> = about["enum"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|v| v.len() <= 80).take(40).collect();
        let (ko, en) = label(name);
        let value = if Some(name) == title {
            draft.title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MOST_TITLE).collect()
        } else if Some(name) == text {
            let text: String = draft.text.trim().chars().take(MOST_TEXT - 200).collect();
            if text.is_empty() { text } else { format!("{text}\n\n---\nFDAI · {}", draft.at) }
        } else if choices.contains(&"create") {
            String::from("create")
        } else if name == "issueTypeName" && !choices.is_empty() {
            let usual = ["Bug", "Issue", "Product Backlog Item", "User Story", "Task"];
            let last = kept[name].as_str().filter(|last| choices.contains(last));
            last.or_else(|| usual.into_iter().find(|one| choices.contains(one))).unwrap_or(choices[0]).to_string()
        } else {
            kept[name].as_str().unwrap_or_default().to_string()
        };
        let input = match kind {
            _ if !choices.is_empty() => "select",
            "boolean" => "select",
            "integer" | "number" => "number",
            _ if Some(name) == text => "textarea",
            _ => "text",
        };
        let mut out = field(&format!("arguments.{name}"), (&ko, &en), input, &value);
        out["required"] = json!(must.contains(&name));
        if input == "select" {
            let choices = if kind == "boolean" { vec!["true", "false"] } else { choices };
            out["options"] = choices.iter().map(|one| match *one {
                "true" => json!({ "value": one, "label_ko": "예", "label_en": "Yes" }),
                "false" => json!({ "value": one, "label_ko": "아니요", "label_en": "No" }),
                "create" => json!({ "value": one, "label_ko": "새로 만들기", "label_en": "Create" }),
                "update" => json!({ "value": one, "label_ko": "있는 것 바꾸기", "label_en": "Update" }),
                other => json!({ "value": other, "label_ko": other, "label_en": other }),
            }).collect();
        } else if input == "number" {
            (out["min"], out["max"]) = (json!(0), json!(999_999_999));
        }
        out["wide"] = json!(Some(name) == title || Some(name) == text);
        // What is rarely needed stays folded.
        out["more"] = json!(!must.contains(&name) && Some(name) != title && Some(name) != text && !["labels", "tags"].contains(&name));
        out
    }).collect();
    let what_en = match place.way {
        Way::Repository(_) if input_of(tool, &["issueTypeName"]).is_some() => "create a work item",
        Way::Repository(_) => "create an issue",
        Way::Server(_) if tool.title.is_empty() => &tool.name,
        Way::Server(_) => &tool.title,
    };
    let what = if tool.title.is_empty() { &tool.name } else { &tool.title };
    json!({
        "kind": "order", "order": "outside_write", "id": format!("outside-write-{id}"),
        "title_ko": format!("{}에 올리기: {what}", server), "title_en": format!("Post to {}: {what_en}", server),
        "note_ko": format!("아래 내용이 그대로 {}에 저장되고, 그곳을 볼 수 있는 사람이 모두 봅니다. 밖에 알리면 안 되는 이름은 지우고 보내세요.", server),
        "note_en": format!("{} stores exactly what stands below, and everybody who can see it there reads it. Remove names that must not leave your organization.", server),
        "submit_ko": format!("{}에 올리기", server), "submit_en": format!("Post to {}", server),
        "endpoint": ENDPOINT,
        "body": { "tool": format!("{}:{}", place.slot, tool.name), "hash": tool.hash, "request_id": id },
        "fields": fields,
    })
}

/// The tools of a server that an Owner picked for writing, as the server describes them now.
fn writers<'a>(server: &ConnectedServer, listing: &'a Listing) -> Vec<&'a Tool> {
    listing.tools.iter()
        .filter(|t| !t.read_only && !t.destructive && !t.suspicious && is_usable(t) && server.writes.iter().any(|(name, hash)| *name == t.name && *hash == t.hash))
        .collect()
}

async fn listing_of(state: &AppState, server: &ConnectedServer) -> Result<Listing, Problem> {
    if let Some(known) = known_listing(server).filter(|l| writers(server, l).len() == server.writes.len()) {
        return Ok(known);
    }
    let listing = list_tools(&server.endpoint, server.token.as_deref()).await?;
    remember(state, server, &listing).await;
    Ok(listing)
}

fn kept_key(slot: &str, tool: &str) -> String {
    format!("chat:outside-write:{slot}:{tool}")
}

async fn kept_values(state: &AppState, slot: &str, tool: &str) -> Value {
    let found = crate::repos::settings::fetch_kv_exact(&state.db, &kept_key(slot, tool)).await;
    found.ok().flatten().map_or(Value::Null, |(mut value, _)| value["kept"].take())
}

async fn forms_of(state: &AppState, server: &ConnectedServer, draft: &Draft<'_>) -> Result<Vec<Value>, Problem> {
    let listing = listing_of(state, server).await?;
    let mut forms = Vec::new();
    for tool in writers(server, &listing) {
        let place = Place::of_server(server.clone(), tool);
        forms.push(form_of(&place, draft, &kept_values(state, &place.slot, &tool.name).await, &new_id()));
    }
    if forms.is_empty() { Err(Problem::new("tool_changed")) } else { Ok(forms) }
}

fn refusal(status: StatusCode, code: &str) -> Response {
    secure_json_response(status, json!({ "error": code }))
}

/// The forms for one stored answer.
pub(super) async fn api_outside_forms(
    State(state): State<AppState>, Extension(store): Extension<SharedChatStore>, headers: HeaderMap, Path((session, turn)): Path<(String, u64)>,
) -> Response {
    let Some(turn) = turn_of(&state, &store, &headers, &session, turn).await else { return refusal(StatusCode::NOT_FOUND, "answer_not_found") };
    let Some(found) = connected_for_chat(&state).await else { return refusal(StatusCode::BAD_GATEWAY, "settings_read_failed") };
    let servers: Vec<ConnectedServer> = found.ready.into_iter().filter(|s| !s.writes.is_empty()).collect();
    let text = |key: &str| redact_sensitive_text(turn[key].as_str().unwrap_or_default());
    let (title, body, at) = (text("user_message"), text("assistant_answer"), super::answer_delivery::minute(turn["recorded_at"].as_str().unwrap_or_default()));
    let draft = Draft { title: &title, text: &body, at: &at };
    let asked = futures_util::future::join_all(servers.iter().map(|server| forms_of(&state, server, &draft))).await;
    let (mut forms, mut problems) = (Vec::new(), Vec::new());
    for (server, outcome) in servers.iter().zip(asked) {
        match outcome {
            Ok(found) => forms.extend(found),
            Err(problem) => problems.push(json!({ "name": server.name, "code": problem.code })),
        }
    }
    let places = issues::targets(&state.db).await;
    let connected = servers.len() + places.len();
    for made in futures_util::future::join_all(places.into_iter().map(Place::of_repository)).await {
        match made {
            Ok(place) => forms.push(form_of(&place, &draft, &kept_values(&state, &place.slot, &place.tool.name).await, &new_id())),
            Err((name, code)) => problems.push(json!({ "name": name, "code": code })),
        }
    }
    let may = require_chat_action_role(&state, &headers, MutationAuthPolicy::operator_write()).await.is_ok();
    secure_json_response(StatusCode::OK, json!({ "forms": forms, "problems": problems, "connected": connected, "can_send": may }))
}

/* ---------- The order in a question ---------- */

/// Whether a question asks only to put something into another service. "Find the cause and file an issue" needs
/// an answer first, and the button below that answer then posts it.
fn asks_to_post(question: &str) -> bool {
    const KO: [&str; 15] = [
        "만들어줘", "만들어 줘", "만들어주", "만들어 주", "만들자", "등록해", "올려줘", "올려 줘", "올려주", "올려 주", "남겨줘", "남겨 줘", "작성해", "달아줘", "달아 줘",
    ];
    const KO_THINGS: [&str; 6] = ["이슈", "티켓", "댓글", "코멘트", "페이지", "작업 항목"];
    const EN: [&str; 7] = ["create ", "open ", "file ", "post ", "add ", "write ", "raise "];
    const EN_THINGS: [&str; 6] = ["issue", "ticket", "comment", "page", "bug", "work item"];
    const FIRST_LOOK: [&str; 24] = [
        "찾아", "조사", "분석", "확인해", "확인하", "알아보", "살펴", "원인을", "어떻게", "방법", "왜 ", "할까", "있어", "있나", "야 하",
        "find ", "investigate", "analy", "check ", "look ", "how ", "why ", "should ", "what ",
    ];
    let text = question.to_lowercase();
    if text.chars().count() > 300 || FIRST_LOOK.iter().any(|word| text.contains(word)) {
        return false;
    }
    let text = text.trim_start_matches("please ").trim_start_matches("can you ");
    KO.iter().any(|word| text.contains(word)) && KO_THINGS.iter().chain(&EN_THINGS).any(|thing| text.contains(thing))
        || EN.iter().any(|word| text.starts_with(word)) && EN_THINGS.iter().any(|thing| text.contains(thing))
}

/// The tool that fits the words: a comment for a comment, otherwise one that makes something new.
fn fitting<'a>(tools: &[&'a Tool], question: &str) -> Option<&'a Tool> {
    let question = question.to_lowercase();
    let comment = ["댓글", "코멘트", "comment"].iter().any(|word| question.contains(word));
    let page = ["페이지", "page"].iter().any(|word| question.contains(word));
    tools.iter().copied().max_by_key(|t| {
        let name = t.name.to_lowercase();
        let has = |word: &str| i32::from(name.contains(word));
        let wanted = if comment { has("comment") * 8 } else if page { has("page") * 8 - has("comment") * 4 } else { has("issue") * 4 + has("ticket") * 4 - has("comment") * 8 };
        // Of equal ones the first stays, so the later ones must not win.
        (wanted + has("create") * 2 + has("write"), std::cmp::Reverse(tools.iter().position(|one| one.name == t.name)))
    })
}

/// The repository that the words name, or else the only one of the named service. A new comment or page is no issue.
fn named_repository(all: Vec<issues::Target>, question: &str) -> Option<issues::Target> {
    if ["댓글", "코멘트", "comment", "페이지", "page"].iter().any(|word| question.contains(word)) {
        return None;
    }
    let of_service = |one: &issues::Target| {
        let words: &[&str] = match one.place.service {
            Service::GitHub => &["github", "깃허브", "깃헙"],
            Service::GitLab => &["gitlab", "깃랩"],
            Service::AzureDevOps => &["azure devops", "devops", "데브옵스", "azure boards", "작업 항목", "work item"],
        };
        words.iter().any(|word| stands_in(question, word))
    };
    let named = |one: &issues::Target| one.place.repository.to_lowercase().rsplit('/').next().is_some_and(|name| stands_in(question, name));
    let (mut by_name, others): (Vec<_>, Vec<_>) = all.into_iter().partition(named);
    if by_name.len() == 1 {
        return by_name.pop();
    }
    let mut of_service: Vec<_> = by_name.into_iter().chain(others).filter(of_service).collect();
    if of_service.len() == 1 { of_service.pop() } else { None }
}

/// The form for "file this as an issue in GitHub", with the last answer of the conversation in it.
pub(super) async fn asked(state: &AppState, req: &ParsedStreamRequest, history: &[Value]) -> Option<PlannedEvidence> {
    if !req.asked_agents.is_empty() || !asks_to_post(&req.raw_prompt) || detect_sensitive_exfiltration_intent(&req.raw_prompt) {
        return None;
    }
    let question = req.raw_prompt.to_lowercase();
    let server = connected_for_chat(state).await?.ready.into_iter().find(|s| !s.writes.is_empty() && is_named(s, &question));
    let place = match server {
        Some(server) => {
            let listing = listing_of(state, &server).await.ok()?;
            let tool = fitting(&writers(&server, &listing), &question)?.clone();
            Place::of_server(server, &tool)
        }
        None => Place::of_repository(named_repository(issues::targets(&state.db).await, &question)?).await.ok()?,
    };
    let last = |role: &str| history.iter().rev().find(|m| m["role"] == role).and_then(|m| m["content"].as_str()).map(redact_sensitive_text).unwrap_or_default();
    let (title, text) = (last("user"), last("assistant"));
    let at = super::answer_delivery::minute(&now_utc_iso());
    let form = form_of(&place, &Draft { title: &title, text: &text, at: &at }, &kept_values(state, &place.slot, &place.tool.name).await, &new_id());
    let mut planned = PlannedEvidence::unread();
    planned.plan.intent = String::from("outside_write");
    planned.plan.reading = if asked_in_english(req) { format!("Post to {}", place.name) } else { format!("{}에 올리기", place.name) };
    let (ko, en) = if text.is_empty() {
        ("아래에 제목과 본문을 적고", "Write a title and a text below")
    } else {
        ("바로 앞 답변을 아래에 옮겨 놓았습니다. 내용을 확인하고", "The last answer stands in the form below. Check it")
    };
    planned.order = PlannedOrder {
        form: Some(form),
        statement_ko: format!("아직 올리지 않았습니다. {ko} 버튼을 누르면 {}에 한 번 올라갑니다.", place.name),
        statement_en: format!("Nothing was posted yet. {en}, then press the button to post it once to {}.", place.name),
    };
    Some(planned)
}

/* ---------- Sending ---------- */

/// A value that looks like a key or a password. A mail address is none: some services name a person by it.
fn holds_a_secret(text: &str) -> bool {
    let marks = |text: &str| text.matches("[REDACTED").count() - text.matches("[REDACTED:EMAIL]").count();
    marks(&redact_sensitive_text(text)) > marks(text)
}

/// The values of the form as the tool wants them, or what is wrong with which input.
fn arguments_of(tool: &Tool, given: &Value) -> Result<Map<String, Value>, (&'static str, String)> {
    let mut out = Map::new();
    for (name, value) in given.as_object().into_iter().flatten() {
        let about = &tool.input["properties"][name.as_str()];
        let kind = kind_of(about).filter(|_| is_plain_name(name)).ok_or(("unknown_input", String::new()))?;
        let text = match value {
            Value::String(text) => text.trim().replace("\r\n", "\n"),
            Value::Number(number) => number.to_string(),
            _ => return Err(("invalid_input", name.clone())),
        };
        if text.is_empty() {
            continue;
        }
        let wrong = || ("invalid_input", name.clone());
        if text.chars().count() > MOST_TEXT || text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err(wrong());
        }
        if holds_a_secret(&text) {
            return Err(("holds_a_secret", name.clone()));
        }
        let value = match kind {
            "integer" => json!(text.parse::<i64>().map_err(|_| wrong())?),
            "number" if text.parse::<i64>().is_ok() => json!(text.parse::<i64>().unwrap_or_default()),
            "number" => json!(text.parse::<f64>().ok().filter(|n| n.is_finite()).ok_or_else(wrong)?),
            "boolean" => json!(text.parse::<bool>().map_err(|_| wrong())?),
            "list of strings" => {
                let items: Vec<&str> = text.split([',', '\n']).map(str::trim).filter(|one| !one.is_empty()).collect();
                if items.len() > MOST_ITEMS {
                    return Err(wrong());
                }
                json!(items)
            }
            _ => json!(text),
        };
        if about["enum"].as_array().is_some_and(|choices| !choices.contains(&value)) {
            return Err(wrong());
        }
        out.insert(name.clone(), value);
    }
    match required(tool).into_iter().find(|name| !out.contains_key(*name)) {
        Some(missing) => Err(("input_missing", missing.to_string())),
        None => Ok(out),
    }
}

/// What the next form starts with: short values that say where to, never the texts themselves.
fn worth_keeping(tool: &Tool, sent: &Map<String, Value>) -> Value {
    let must = required(tool);
    let (title, text) = (input_of(tool, &TITLES), input_of(tool, &TEXTS));
    let of_use = |name: &str| must.contains(&name) && Some(name) != title && Some(name) != text && !name.to_lowercase().contains("issue") || name == "issueTypeName";
    sent.iter()
        .filter(|(name, value)| of_use(name) && value.as_str().is_some_and(|v| v.chars().count() <= 100))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect::<Map<_, _>>()
        .into()
}

/// The page of the new entry. Addresses for programs are left out.
fn link_of(reply: &Reply) -> Option<String> {
    let usable = |raw: &str| {
        let rest = raw.strip_prefix("https://")?;
        let host = rest.split('/').next()?;
        let plain = raw.len() <= 500 && raw.is_ascii() && !raw.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'<>()[]\\`".contains(c));
        (plain && host.contains('.') && !host.contains('@') && !host.starts_with("api.") && !rest.contains("/rest/api/")).then(|| raw.to_string())
    };
    let data = if reply.data.is_null() { serde_json::from_str(reply.text.trim()).unwrap_or(Value::Null) } else { reply.data.clone() };
    let inner = data.as_object().into_iter().flat_map(|all| all.values()).filter(|v| v.is_object());
    let named = std::iter::once(&data).chain(inner)
        .flat_map(|one| ["html_url", "web_url", "webUrl", "url", "link"].map(|key| one[key].as_str()))
        .flatten().find_map(usable);
    named.or_else(|| {
        reply.text.match_indices("https://").find_map(|(at, _)| {
            let rest = &reply.text[at..];
            let end = rest.find(|c: char| c.is_whitespace() || "\"'<>()[]\\`,".contains(c)).unwrap_or(rest.len());
            usable(rest[..end].trim_end_matches(['.', ';', ':']))
        })
    })
}

/// How a call ended.
#[derive(Debug, PartialEq)]
enum Outcome {
    /// `key` is how the service calls the new entry, when it said so beside the link.
    Posted { link: Option<String>, words: String, key: Option<String> },
    /// The service did not take it, in its own words.
    Refused(String),
    NotSent(String),
    /// It left, and no usable answer came back. It may be there.
    Unknown,
}

fn plain_words(text: &str, most: usize) -> String {
    harmless(text).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

fn outcome_of(answer: Result<(Listing, Vec<Result<Reply, Problem>>), Problem>) -> Outcome {
    match answer {
        // The time ran out over all steps, so the call may have been the last of them.
        Err(problem) if problem.code == "timeout" => Outcome::Unknown,
        Err(problem) => Outcome::NotSent(problem.code),
        Ok((_, replies)) => match replies.into_iter().next() {
            Some(Ok(reply)) if reply.failed => Outcome::Refused(plain_words(&reply.text, 300)),
            Some(Ok(reply)) => {
                let link = link_of(&reply);
                let words = if link.is_some() { String::new() } else { plain_words(&reply.text, 300) };
                Outcome::Posted { link, words, key: super::outside_entries::key_in(&reply) }
            }
            Some(Err(problem)) if ["timeout", "cut_off", "server_failed", "answer_too_large", "not_a_tool_server", "redirected"].contains(&problem.code.as_str()) => Outcome::Unknown,
            Some(Err(problem)) => Outcome::NotSent(problem.code),
            None => Outcome::Unknown,
        },
    }
}

/// The place and tool of a form, as they are now.
async fn place_of_form(state: &AppState, slot: &str, name: &str, hash: &str) -> Result<Place, (StatusCode, String)> {
    let refused = |status: StatusCode, code: &str| (status, code.to_string());
    let changed = || refused(StatusCode::CONFLICT, "tool_changed");
    let Ok(number) = slot.parse::<u8>() else {
        let target = issues::targets(&state.db).await.into_iter().find(|one| one.id == slot).ok_or_else(|| refused(StatusCode::CONFLICT, "not_connected"))?;
        let place = Place::of_repository(target).await.map_err(|(_, code)| refused(StatusCode::BAD_GATEWAY, code))?;
        return if place.tool.name == name && place.tool.hash == hash { Ok(place) } else { Err(changed()) };
    };
    let found = connected_for_chat(state).await.ok_or_else(|| refused(StatusCode::BAD_GATEWAY, "settings_read_failed"))?;
    let server = found.ready.into_iter().find(|s| s.slot == number).ok_or_else(|| refused(StatusCode::CONFLICT, "not_connected"))?;
    let listing = listing_of(state, &server).await.map_err(|problem| refused(StatusCode::BAD_GATEWAY, &problem.code))?;
    // The form belongs to the tool as the person saw it.
    let tool = writers(&server, &listing).into_iter().find(|t| t.name == name && t.hash == hash).cloned().ok_or_else(changed)?;
    Ok(Place::of_server(server, &tool))
}

pub(super) async fn api_outside_write(State(state): State<AppState>, Extension(store): Extension<SharedChatStore>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return refusal(StatusCode::FORBIDDEN, code);
    }
    let person = match verify_mutation_actor(&headers, state.db.is_configured(), MutationAuthPolicy::operator_write()).await {
        Ok(person) => person.id,
        Err((status, code)) => return refusal(status, code),
    };
    if !state.db.mutations_allowed() {
        return refusal(StatusCode::FORBIDDEN, "db_writes_disabled");
    }
    let Some(_write_lease) = try_acquire_chat_write_lease() else { return refusal(StatusCode::TOO_MANY_REQUESTS, "busy") };
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let text = |key: &str| body[key].as_str().unwrap_or_default();
    let id = text("request_id");
    let Some((slot, name)) = text("tool").split_once(':') else {
        return refusal(StatusCode::UNPROCESSABLE_ENTITY, "unknown_tool");
    };
    if !(8..=80).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return refusal(StatusCode::UNPROCESSABLE_ENTITY, "invalid_request_id");
    }
    let place = match place_of_form(&state, slot, name, text("hash")).await {
        Ok(place) => place,
        Err((status, code)) => return refusal(status, &code),
    };
    let tool = &place.tool;
    let arguments = match arguments_of(tool, &body["arguments"]) {
        Ok(arguments) => arguments,
        Err((code, input)) => return secure_json_response(StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": code, "input": input })),
    };
    let (title, kept) = (input_of(tool, &TITLES).and_then(|name| arguments.get(name)).and_then(Value::as_str).unwrap_or_default().to_string(), worth_keeping(tool, &arguments));
    let record = |outcome: &str, link: Option<&str>| json!({
        "id": id, "at": now_utc_iso(), "by": person, "connection": slot, "name": place.name, "address": place.address, "tool": tool.name,
        "title": title.chars().take(MOST_TITLE).collect::<String>(), "kept": kept, "outcome": outcome, "link": link,
    });
    // One form, one call: whoever comes second finds the first one here.
    let first = json!({ "decision": new_id(), "actor": person, "at": now_utc_iso(), "tool": text("tool") });
    match state.db.record_first_audited_decision(&format!("chat:outside-write-once:{id}"), &first.to_string(), &person, "chat_outside_write_confirmed", id).await {
        Ok(_) => {}
        Err(reason) if reason == "decision_already_recorded" => return refusal(StatusCode::CONFLICT, "already_sent"),
        Err(_) => return refusal(StatusCode::SERVICE_UNAVAILABLE, "not_recorded"),
    }
    let key = kept_key(slot, name);
    if state.db.execute_audited_kv_mutation(&key, &record("sending", None).to_string(), &person, "chat_outside_write_sending", &format!("{id}-sending")).await.is_err() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "not_recorded");
    }
    let sent = arguments.clone();
    let outcome = place.send(arguments).await;
    let (word, link) = match &outcome {
        Outcome::Posted { link, .. } => ("posted", link.as_deref()),
        Outcome::Refused(_) => ("refused", None),
        Outcome::NotSent(_) => ("not_sent", None),
        Outcome::Unknown => ("unknown", None),
    };
    let kind = if word == "posted" { "chat_outside_write_posted" } else { "chat_outside_write_failed" };
    if let Err(reason) = state.db.execute_audited_kv_mutation(&key, &record(word, link).to_string(), &person, kind, &format!("{id}-ended")).await {
        // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
        eprintln!("[fdai-console] the outcome of a post to another service is missing in the audit log: {}", reason.escape_debug());
    }
    match outcome {
        Outcome::Posted { link, words, key } => {
            let owner = crate::access_gate::private_data_viewer(&state, &headers).await.owner_id().to_string();
            let entry = super::outside_entries::new_entry((id, &owner), (slot, &place.address, &place.name, name), &title, &sent, link, key);
            let link = entry.link.clone();
            super::outside_entries::keep(&state, &entry).await;
            keep_in_conversation(&state, &store, &headers, text("session_id"), text("lang") == "en", &place.name, &title, link.as_deref()).await;
            secure_json_response(StatusCode::OK, json!({ "posted": true, "name": place.name, "link": link, "words": words }))
        }
        Outcome::Refused(words) => secure_json_response(StatusCode::BAD_GATEWAY, json!({ "error": "service_refused", "name": place.name, "words": words })),
        Outcome::NotSent(code) => refusal(StatusCode::BAD_GATEWAY, &code),
        Outcome::Unknown => secure_json_response(StatusCode::BAD_GATEWAY, json!({ "error": "outcome_unknown", "name": place.name })),
    }
}

/// A later question of the conversation can then refer to the entry.
#[allow(clippy::too_many_arguments)]
async fn keep_in_conversation(state: &AppState, store: &SharedChatStore, headers: &HeaderMap, session: &str, english: bool, server: &str, title: &str, link: Option<&str>) {
    let session = sanitize_session_id(Some(session), "");
    if session.is_empty() || session == "active" {
        return;
    }
    let asked = if english { format!("Post to {server}") } else { format!("{server}에 올리기") };
    let mut req = parse_stream_request(&json!({ "message": asked, "session_id": session, "locale": if english { "en" } else { "ko" } }));
    req.viewer = private_data_viewer(state, headers).await;
    let place = match (link, english) {
        (Some(link), true) => format!("[Open the entry]({link})"),
        (Some(link), false) => format!("[올린 글 열기]({link})"),
        (None, true) => String::from("The service gave no link to it."),
        (None, false) => String::from("서비스가 링크를 주지 않았습니다."),
    };
    let title = title.replace(['[', ']', '`', '*', '\n'], " ");
    let text = if english { format!("Posted to {server}: {title}\n\n{place}") } else { format!("{server}에 올렸습니다: {title}\n\n{place}") };
    persist_chat_turn(store, Some(&state.db), &req, &text, "measured", "outside-service", "confirmed_by_person", None, 0, &[], &[], &None, &[], None, None, Vec::new(), None).await;
}

#[cfg(test)]
#[path = "outside_writes_tests.rs"]
mod tests;
