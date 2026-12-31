// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Questions from Telegram.
//!
//! The Operator is the one reader of the bot: Telegram gives a message to a single reader only. It answers in
//! the connected chat when that is a private one, because then a settings administrator has connected exactly
//! this person. A group only gets the alerts, since anybody can join it. Answers read data and never change or
//! approve anything. Chats that are not connected yet are kept in memory for the choice on the settings screen.

use crate::chat_access::telegram_may_ask;
use crate::chat_alerts::{is_alert_id, stored_detail};
use crate::slack_bidirectional_gateway::{
    ask_console_chat, parse_env_file_value, require_slack_admin_operator, resolve_workspace_root,
};
use crate::slack_channel_formatter::{extract_console_route_links, is_markdown_table_separator, parse_markdown_table_row, resolve_console_public_base_url};
use fdai_adapter_cloud::alert_mail::chat::{Reach, TelegramStyle, DETAIL_PREFIX, REACH_SETTING, TELEGRAM_STYLE_SETTING};
use fdai_contracts::telegram::{self, BOT_TOKEN_SETTING, CHAT_ID_SETTING};
use fdai_http_runtime::axum::{extract::State, http::{HeaderMap, StatusCode}, response::Response, routing::get, Router};
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::telegram_api::{self as api, call, Refusal};
use fdai_http_runtime::tokio::{self, sync::Semaphore, time::{sleep, Duration}};
use fdai_http_runtime::OperatorRole;
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

const LONG_POLL: Duration = Duration::from_secs(10);
const LOOK_FOR_TOKEN_EVERY: Duration = Duration::from_secs(3);
/// A question that waited longer, for example while the service was off, is not answered any more.
const MAX_QUESTION_AGE_SECS: i64 = 300;
const TELL_AGAIN_AFTER_SECS: i64 = 600;
const MAX_CHATS: usize = 20;
const MAX_QUESTION_CHARS: usize = 2000;
const MAX_ANSWER_CHARS: usize = 9000;
const MAX_PART_CHARS: usize = 3500;
const MAX_LINK_BUTTONS: usize = 2;
/// Another reader is only reported when it stays. An own request that broke off can linger for a moment.
const BUSY_TIMES: u32 = 3;

#[derive(Default)]
struct View {
    bot_number: Option<String>,
    bot_name: Option<String>,
    receiving: bool,
    problem: Option<String>,
    chats: Vec<Value>,
    told: BTreeMap<String, i64>,
    answered: u64,
}

#[derive(Clone)]
pub struct TelegramGateway {
    view: Arc<RwLock<View>>,
    answering: Arc<Semaphore>,
}

impl Default for TelegramGateway {
    fn default() -> Self {
        Self { view: Arc::default(), answering: Arc::new(Semaphore::new(2)) }
    }
}

fn setting(name: &str) -> Option<String> {
    let saved = fdai_contracts::runtime_settings::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    saved.or_else(|| {
        let files = resolve_workspace_root().join(".fdai");
        ["local-runtime.env", "local-channel-edge.env"].iter().find_map(|file| parse_env_file_value(&files.join(file), name))
    })
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// What to do with one message.
#[derive(Debug, PartialEq)]
enum Act {
    Nothing,
    Say { chat: String, text: &'static str, once: bool },
    Answer { chat: String, question: String, korean: bool },
    /// Somebody pressed "show details" below an alert. The press waits for a sign that it was seen.
    Details { press: String, chat: String, alert: String, below: Option<i64>, korean: bool },
    EndPress { press: String },
}

const HELP: (&str, &str) = (
    "FDAI에 연결된 채팅입니다. 궁금한 점을 그대로 보내세요.\n\n예: 지금 심각한 알림이 몇 건이야?\n\n승인은 콘솔에서 합니다.",
    "This chat is connected to FDAI. Just send your question.\n\nExample: How many critical alerts are open?\n\nApprovals are given in the console.",
);
const NOT_CONNECTED: (&str, &str) = (
    "아직 FDAI와 연결되지 않은 채팅입니다. FDAI 콘솔의 설정 > 외부 연동 > 메신저에서 Telegram을 연결하세요.",
    "This chat is not connected to FDAI yet. Connect Telegram in the FDAI console under Settings > Integrations > Messenger.",
);
const GROUP_ONLY_ALERTS: (&str, &str) = (
    "그룹에는 알림만 보냅니다. 질문은 봇과 일대일로 연결한 채팅에서 할 수 있습니다.",
    "A group only gets alerts. Questions work in a private chat that is connected.",
);
const ONLY_TEXT: (&str, &str) = ("글로 쓴 질문에만 답할 수 있습니다.", "Only written questions can be answered.");
const NO_ANSWER: (&str, &str) = (
    "지금은 답하지 못했습니다. 잠시 뒤에 다시 물어보세요.",
    "There is no answer right now. Ask again in a moment.",
);

const ACCESS_REMOVED: (&str, &str) = (
    "이 채팅을 연결한 사람의 FDAI 접근이 회수되어 답할 수 없습니다. 필요하면 FDAI 소유자에게 요청하세요.",
    "The person who connected this chat no longer has access to FDAI, so there is no answer. If you need it, ask an FDAI Owner.",
);
const GONE: (&str, &str) = ("이 알림은 더 이상 보관되어 있지 않습니다.", "This alert is no longer stored.");
const NOT_READ: (&str, &str) = (
    "지금은 내용을 불러오지 못했습니다. 잠시 뒤에 다시 누르세요.",
    "The details could not be read right now. Press again in a moment.",
);

fn pick(text: (&'static str, &'static str), korean: bool) -> &'static str {
    if korean { text.0 } else { text.1 }
}

/// A press counts only in the connected private chat, like a question. The number of a private chat is the
/// number of its person, so nobody else can press there.
fn decide_press(press: &Value, connected: Option<&str>) -> Act {
    let Some(id) = press["id"].as_str().map(str::to_string) else { return Act::Nothing };
    let chat = press.pointer("/message/chat/id").and_then(Value::as_i64);
    let private = press.pointer("/message/chat/type").and_then(Value::as_str) == Some("private");
    let same_person = private && chat.is_some() && chat == press.pointer("/from/id").and_then(Value::as_i64);
    let alert = press["data"].as_str().and_then(|data| data.strip_prefix(DETAIL_PREFIX));
    match (chat.map(|chat| chat.to_string()), alert) {
        (Some(chat), Some(alert)) if same_person && connected == Some(chat.as_str()) && is_alert_id(alert) => Act::Details {
            press: id,
            chat,
            alert: alert.to_string(),
            below: press.pointer("/message/message_id").and_then(Value::as_i64),
            korean: press.pointer("/from/language_code").and_then(Value::as_str).is_none_or(|l| l.starts_with("ko")),
        },
        _ => Act::EndPress { press: id },
    }
}

fn decide(update: &Value, connected: Option<&str>, bot: Option<&str>, now: i64) -> Act {
    if !update["callback_query"].is_null() {
        return decide_press(&update["callback_query"], connected);
    }
    let message = &update["message"];
    let from = &message["from"];
    let Some(chat) = message.pointer("/chat/id").and_then(Value::as_i64).map(|id| id.to_string()) else { return Act::Nothing };
    if from["is_bot"] == true || now - message["date"].as_i64().unwrap_or(0) > MAX_QUESTION_AGE_SECS {
        return Act::Nothing;
    }
    let text = message["text"].as_str().map(str::trim).unwrap_or_default();
    // Telegram tells the language of the app. A Korean question counts as Korean all the same.
    let korean = from["language_code"].as_str().is_none_or(|l| l.starts_with("ko"))
        || text.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c));
    let is_connected = connected == Some(chat.as_str());
    let say = |text, once| Act::Say { chat: chat.clone(), text: pick(text, korean), once };
    if message.pointer("/chat/type").and_then(Value::as_str) != Some("private") {
        let asked = bot.is_some_and(|b| text.contains(&format!("@{b}")));
        return if is_connected && asked && api::start_code(text).is_none() { say(GROUP_ONLY_ALERTS, true) } else { Act::Nothing };
    }
    if !is_connected {
        // With a code, the settings screen is about to connect this chat.
        return if api::start_code(text).is_some() { Act::Nothing } else { say(NOT_CONNECTED, true) };
    }
    if text.is_empty() {
        // Telegram also reports, for example, a pinned message. Only things that a person sent get a reply.
        let sent = ["photo", "voice", "audio", "video", "document", "sticker", "location"].iter().any(|k| !message[*k].is_null());
        return if sent { say(ONLY_TEXT, false) } else { Act::Nothing };
    }
    if api::start_code(text).is_some() {
        return Act::Nothing; // connected a moment ago; the console sends the greeting
    }
    if matches!(text.to_ascii_lowercase().as_str(), "/start" | "/help" | "help" | "도움말") {
        return say(HELP, false);
    }
    Act::Answer { chat, question: text.chars().take(MAX_QUESTION_CHARS).collect(), korean }
}

impl TelegramGateway {
    fn edit(&self, change: impl FnOnce(&mut View)) {
        if let Ok(mut view) = self.view.write() {
            change(&mut view);
        }
    }

    fn keep_chats(&self, updates: &Value) {
        let mut found = api::chats_of(updates);
        self.edit(|view| {
            view.chats.retain(|old| match found.iter_mut().find(|new| new["id"] == old["id"]) {
                Some(new) => {
                    if new["code"].is_null() {
                        new["code"] = old["code"].clone();
                    }
                    false
                }
                None => true,
            });
            found.append(&mut view.chats);
            found.retain(|chat| chat["left"] == false);
            found.truncate(MAX_CHATS);
            view.chats = found;
        });
    }

    /// Whether a chat has not been told this lately. Strangers can write to a bot, so replies are rare.
    fn may_tell(&self, chat: &str, now: i64) -> bool {
        let mut fresh = false;
        self.edit(|view| {
            view.told.retain(|_, at| now - *at < TELL_AGAIN_AFTER_SECS);
            fresh = view.told.len() < 200 && !view.told.contains_key(chat);
            if fresh {
                view.told.insert(chat.to_string(), now);
            }
        });
        fresh
    }

    fn take(&self, token: &str, update: &Value) {
        let bot = self.view.read().ok().and_then(|v| v.bot_name.clone());
        match decide(update, setting(CHAT_ID_SETTING).as_deref(), bot.as_deref(), now()) {
            Act::Nothing => {}
            Act::Say { chat, text, once } => {
                if !once || self.may_tell(&chat, now()) {
                    let token = token.to_string();
                    tokio::spawn(async move {
                        if let Err(why) = call(&token, "sendMessage", &telegram::message(&chat, text)).await {
                            eprintln!("[telegram] stage=reply code={}", why.code);
                        }
                    });
                }
            }
            Act::Answer { chat, question, korean } => {
                let (this, token) = (self.clone(), token.to_string());
                tokio::spawn(async move { this.answer(&token, &chat, &question, korean).await });
            }
            Act::EndPress { press } => {
                let token = token.to_string();
                tokio::spawn(async move { let _ = call(&token, "answerCallbackQuery", &json!({ "callback_query_id": press })).await; });
            }
            Act::Details { press, chat, alert, below, korean } => {
                let token = token.to_string();
                tokio::spawn(async move { show_details(&token, &press, &chat, &alert, below, korean).await });
            }
        }
    }

    async fn answer(&self, token: &str, chat: &str, question: &str, korean: bool) {
        let Ok(_turn) = self.answering.acquire().await else { return };
        let refused = match telegram_may_ask(chat).await {
            Some(true) => None,
            Some(false) => Some(ACCESS_REMOVED),
            None => Some(NO_ANSWER),
        };
        if let Some(text) = refused {
            if let Err(why) = call(token, "sendMessage", &telegram::message(chat, pick(text, korean))).await {
                eprintln!("[telegram] stage=reply code={}", why.code);
            }
            return;
        }
        let typing = async {
            let action = json!({ "chat_id": chat, "action": "typing" });
            loop {
                let _ = call(token, "sendChatAction", &action).await;
                sleep(Duration::from_secs(4)).await; // Telegram shows it for five seconds
            }
        };
        let url = std::env::var("FDAI_CONSOLE_CHAT_URL").ok().map(|u| u.trim().to_string()).filter(|u| !u.is_empty())
            .unwrap_or_else(|| String::from("http://127.0.0.1:5290/api/v1/chat/messages"));
        let session = format!("telegram-{chat}-{}", now() / 86_400);
        let ask = ask_console_chat(&url, question, chat, &session, "telegram_chat", if korean { "ko" } else { "en" });
        let answer = tokio::select! { answer = ask => answer, () = typing => None };
        let sent = match &answer {
            Some(text) => {
                let (base, is_local) = resolve_console_public_base_url(setting("FDAI_CONSOLE_PUBLIC_URL").as_deref(), &url);
                let text: String = text.chars().take(MAX_ANSWER_CHARS).collect();
                let style = TelegramStyle::of(&setting(TELEGRAM_STYLE_SETTING).unwrap_or_default(), chat);
                send_answer(token, chat, &text, (!is_local).then_some(base.as_str()), style, korean).await
            }
            None => call(token, "sendMessage", &telegram::message(chat, pick(NO_ANSWER, korean))).await,
        };
        if let Err(why) = sent {
            eprintln!("[telegram] stage=answer code={}", why.code);
            return;
        }
        if answer.is_some() {
            self.edit(|view| view.answered += 1);
        }
    }

    async fn run(self) {
        let (mut token_now, mut offset, mut busy, mut failed) = (String::new(), 0_i64, 0_u32, 0_u32);
        loop {
            let Some(token) = setting(BOT_TOKEN_SETTING).filter(|t| telegram::is_bot_token(t)) else {
                if !token_now.is_empty() {
                    token_now.clear();
                    self.edit(|view| *view = View::default());
                }
                sleep(LOOK_FOR_TOKEN_EVERY).await;
                continue;
            };
            if token != token_now {
                (offset, busy, failed) = (0, 0, 0);
                self.edit(|view| *view = View { bot_number: Some(api::bot_number(&token).to_string()), ..View::default() });
                token_now.clone_from(&token);
            }
            if self.view.read().is_ok_and(|v| v.bot_name.is_none()) {
                if let Ok(bot) = call(&token, "getMe", &json!({})).await {
                    self.edit(|view| view.bot_name = api::bot_name(&bot));
                }
            }
            match api::updates(&token, offset, LONG_POLL).await {
                Ok(updates) => {
                    (busy, failed) = (0, 0);
                    self.edit(|view| (view.receiving, view.problem) = (true, None));
                    self.keep_chats(&updates);
                    for update in updates.as_array().into_iter().flatten() {
                        offset = offset.max(update["update_id"].as_i64().unwrap_or(0) + 1);
                        self.take(&token, update);
                    }
                }
                Err(why) if why.code == "http_409" && busy + 1 < BUSY_TIMES => {
                    busy += 1;
                    sleep(Duration::from_secs(2)).await;
                }
                Err(why) => {
                    failed = (failed + 1).min(5);
                    if failed == 1 {
                        eprintln!("[telegram] stage=receive code={}", why.code);
                    }
                    self.edit(|view| (view.receiving, view.problem) = (false, Some(why.code)));
                    sleep(Duration::from_secs(u64::from(failed) * 5)).await;
                }
            }
        }
    }
}

/// Reads the messages of the bot for as long as the service runs. A token that is saved later is picked up.
pub fn spawn(gateway: TelegramGateway) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(gateway.run());
    }
}

/// Answers a press: the button stops waiting, and the details follow as a reply to the alert.
async fn show_details(token: &str, press: &str, chat: &str, alert: &str, below: Option<i64>, korean: bool) {
    let detail = match telegram_may_ask(chat).await {
        Some(true) => stored_detail(alert).await.map_err(|gone| if gone { GONE } else { NOT_READ }),
        Some(false) => Err(ACCESS_REMOVED),
        None => Err(NOT_READ),
    };
    let mut seen = json!({ "callback_query_id": press });
    if let Err(why) = &detail {
        seen["text"] = json!(pick(*why, korean));
        seen["show_alert"] = json!(true);
    }
    // Telegram forgets a press after a while. The details are still worth sending.
    let _ = call(token, "answerCallbackQuery", &seen).await;
    let Ok(detail) = detail else { return };
    let mut more = json!({});
    if let Some(message) = below {
        more["reply_parameters"] = json!({ "message_id": message, "allow_sending_without_reply": true });
    }
    if let Err(why) = send_html(token, chat, &detail, &more).await {
        eprintln!("[telegram] stage=details code={}", why.code);
    }
}

/// Sends an answer as one rich message with real tables. When Telegram refuses it, and for apps that do not
/// show it, the basic format goes out in parts.
async fn send_answer(token: &str, chat: &str, text: &str, base: Option<&str>, style: TelegramStyle, korean: bool) -> Result<Value, Refusal> {
    let mut more = json!({});
    let buttons = link_buttons(text, base, korean);
    if !buttons.is_empty() {
        more["reply_markup"] = json!({ "inline_keyboard": buttons });
    }
    if style == TelegramStyle::Rich {
        let mut body = json!({ "chat_id": chat, "rich_message": { "html": to_rich(text, base), "skip_entity_detection": true } });
        add(&mut body, &more);
        match call(token, "sendRichMessage", &body).await {
            Err(why) if why.http_status == Some(400) => {}
            done => return done,
        }
    }
    let parts = parts_of(&to_html(text, base));
    let mut last = Ok(Value::Null);
    for (i, part) in parts.iter().enumerate() {
        last = send_html(token, chat, part, if i + 1 == parts.len() { &more } else { &Value::Null }).await;
        if last.is_err() {
            break;
        }
    }
    last
}

fn add(body: &mut Value, more: &Value) {
    if let (Some(body), Some(more)) = (body.as_object_mut(), more.as_object()) {
        body.extend(more.clone());
    }
}

/// The pages that an answer names, as buttons below it.
fn link_buttons(text: &str, base: Option<&str>, korean: bool) -> Vec<Value> {
    let Some(base) = base else { return Vec::new() };
    let network = std::env::var("FDAI_NETWORK_MODE").unwrap_or_default();
    let mark = match Reach::of(&setting(REACH_SETTING).unwrap_or_default(), &network, base) {
        Reach::Anywhere => "",
        Reach::Private => pick((" (사내망)", " (company network)"), korean),
        Reach::Unknown => return Vec::new(),
    };
    extract_console_route_links(text, base)
        .into_iter()
        .take(MAX_LINK_BUTTONS)
        .map(|(ko, url)| {
            let label = if korean { format!("{ko} 열기{mark}") } else { format!("Open the Console{mark}") };
            json!([{ "text": label, "url": url }])
        })
        .collect::<Vec<_>>()
}

/// Sends a formatted text. When Telegram does not accept the format, the plain text goes out.
async fn send_html(token: &str, chat: &str, html: &str, more: &Value) -> Result<Value, Refusal> {
    let mut body = telegram::message(chat, html);
    body["parse_mode"] = json!("HTML");
    add(&mut body, more);
    match call(token, "sendMessage", &body).await {
        Err(why) if why.http_status == Some(400) => call(token, "sendMessage", &telegram::message(chat, &plain(html))).await,
        done => done,
    }
}

fn escape(raw: &str) -> String {
    raw.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

/// Turns pairs of `mark` into a tag. A mark without a partner stays as it is.
fn paired(line: &str, mark: &str, tag: &str) -> String {
    let pieces: Vec<&str> = line.split(mark).collect();
    let mut out = String::with_capacity(line.len() + 16);
    for (i, piece) in pieces.iter().enumerate() {
        if i > 0 {
            let opens = i % 2 == 1;
            if opens && i + 1 == pieces.len() {
                out.push_str(mark);
            } else {
                out.push_str(&if opens { format!("<{tag}>") } else { format!("</{tag}>") });
            }
        }
        out.push_str(piece);
    }
    out
}

/// `[label](address)`: a link when the Console has an address that a phone can open, else only the label.
fn links(line: &str, base: Option<&str>) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('[') {
        let found = rest[start..].find("](").map(|m| start + m).and_then(|m| Some((m, m + rest[m..].find(')')?)));
        let Some((middle, end)) = found else { break };
        let (label, to) = (&rest[start + 1..middle], &rest[middle + 2..end]);
        out.push_str(&rest[..start]);
        let address = if to.starts_with("https://") {
            Some(to.to_string())
        } else {
            base.filter(|_| to.starts_with('/') && !to.starts_with("//")).map(|b| format!("{b}{to}"))
        };
        match address.filter(|a| !a.contains(['"', ' '])) {
            Some(address) => out.push_str(&format!("<a href=\"{address}\">{label}</a>")),
            None => out.push_str(label),
        }
        rest = &rest[end + 1..];
    }
    out + rest
}

fn inline(raw: &str, base: Option<&str>) -> String {
    paired(&paired(&links(&escape(raw), base), "**", "b"), "`", "code")
}

/// The answer of the Console as a rich message: headings, lists and tables stay what they are.
fn to_rich(markdown: &str, base: Option<&str>) -> String {
    let lines: Vec<&str> = markdown.lines().collect();
    let (mut out, mut i) = (String::with_capacity(markdown.len() * 2), 0);
    let item_of = |line: &str| line.trim_start().strip_prefix("- ").or_else(|| line.trim_start().strip_prefix("* ")).map(str::to_string);
    while let Some(line) = lines.get(i) {
        let bare = line.trim();
        i += 1;
        if bare.is_empty() {
            continue;
        }
        if bare.starts_with("```") {
            let code: Vec<&str> = lines[i..].iter().take_while(|l| !l.trim_start().starts_with("```")).copied().collect();
            i += code.len() + 1;
            out.push_str(&format!("<pre>{}</pre>", escape(&code.join("\n"))));
            continue;
        }
        if let (Some(head), true) = (parse_markdown_table_row(line), lines.get(i).is_some_and(|next| is_markdown_table_separator(next))) {
            i += 1;
            let row = |cells: &[String], tag: &str| {
                let cells: String = cells.iter().map(|c| format!("<{tag}>{}</{tag}>", inline(c.trim(), base))).collect();
                format!("<tr>{cells}</tr>")
            };
            out.push_str(&format!("<table bordered striped compact>{}", row(&head, "th")));
            while let Some(cells) = lines.get(i).and_then(|line| parse_markdown_table_row(line)) {
                out.push_str(&row(&cells, "td"));
                i += 1;
            }
            out.push_str("</table>");
            continue;
        }
        let title = bare.trim_start_matches('#');
        if title.len() < bare.len() && title.starts_with(' ') {
            out.push_str(&format!("<h3>{}</h3>", inline(&title.trim().replace("**", ""), base)));
        } else if let Some(first) = item_of(line) {
            let mut items = vec![first];
            while let Some(next) = lines.get(i).and_then(|line| item_of(line)) {
                items.push(next);
                i += 1;
            }
            let items: String = items.iter().map(|item| format!("<li>{}</li>", inline(item, base))).collect();
            out.push_str(&format!("<ul>{items}</ul>"));
        } else {
            out.push_str(&format!("<p>{}</p>", inline(bare, base)));
        }
    }
    out
}

/// The answer of the Console in the few formats that Telegram knows. Every line closes its own tags.
fn to_html(markdown: &str, base: Option<&str>) -> String {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        if is_markdown_table_separator(line) || line.trim_start().starts_with("```") {
            continue;
        }
        if let Some(cells) = parse_markdown_table_row(line) {
            if lines.get(i + 1).is_some_and(|next| is_markdown_table_separator(next)) {
                continue; // the head of the table
            }
            let cells: Vec<String> = cells.iter().filter(|c| !c.trim().is_empty()).map(|c| inline(c.trim(), base)).collect();
            out.push(format!("• {}", cells.join(" · ")));
            continue;
        }
        let bare = line.trim_start();
        let title = bare.trim_start_matches('#');
        if title.len() < bare.len() && title.starts_with(' ') {
            out.push(format!("<b>{}</b>", inline(&title.trim().replace("**", ""), base)));
        } else if let Some(item) = bare.strip_prefix("- ").or_else(|| bare.strip_prefix("* ")) {
            out.push(format!("• {}", inline(item, base)));
        } else {
            out.push(inline(line, base));
        }
    }
    out.join("\n").trim().to_string()
}

/// Cuts between lines, because Telegram refuses a long message.
fn parts_of(html: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    for line in html.lines() {
        let room = |p: &String| p.chars().count() + line.chars().count() < MAX_PART_CHARS;
        if parts.last().is_some_and(|p| !p.is_empty() && !room(p)) {
            parts.push(String::new());
        }
        if let Some(part) = parts.last_mut() {
            if !part.is_empty() {
                part.push('\n');
            }
            part.push_str(line);
        }
    }
    parts
}

async fn handle_status(State(gateway): State<TelegramGateway>, headers: HeaderMap) -> Response {
    const ROLES: &[OperatorRole] = &[OperatorRole::Reader, OperatorRole::Contributor, OperatorRole::Approver, OperatorRole::Owner];
    respond(&gateway, &headers, ROLES, false).await
}

/// The names of chats are names of people, so only those who may connect one see them.
async fn handle_chats(State(gateway): State<TelegramGateway>, headers: HeaderMap) -> Response {
    const ROLES: &[OperatorRole] = &[OperatorRole::Contributor, OperatorRole::Approver, OperatorRole::Owner];
    respond(&gateway, &headers, ROLES, true).await
}

async fn respond(gateway: &TelegramGateway, headers: &HeaderMap, roles: &[OperatorRole], with_chats: bool) -> Response {
    if let Err(refused) = require_slack_admin_operator(headers, roles).await {
        return refused;
    }
    let mut body = gateway.view.read().map_or_else(|_| json!({}), |view| {
        json!({
            "bot_number": view.bot_number,
            "bot_user_name": view.bot_name,
            "receiving": view.receiving,
            "problem": view.problem,
            "answered_count": view.answered,
            "chats": if with_chats { json!(view.chats) } else { Value::Null },
        })
    });
    body["ok"] = json!(true);
    body["secrets_exposed"] = json!(false);
    fdai_http_runtime::json_no_store(StatusCode::OK, body)
}

pub fn routes(gateway: TelegramGateway) -> Router {
    Router::new()
        .route("/runtime/integrations/telegram/status", get(handle_status))
        .route("/runtime/integrations/telegram/chats", get(handle_chats))
        .with_state(gateway)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(chat: i64, kind: &str, text: &str) -> Value {
        json!({ "update_id": 1, "message": { "date": 1000, "text": text, "chat": { "id": chat, "type": kind }, "from": { "id": 7, "language_code": "en" } } })
    }

    #[test]
    fn only_the_connected_private_chat_gets_answers() {
        let act = |u: &Value, connected| decide(u, connected, Some("ops_bot"), 1010);
        let ask = said(7, "private", "How many alerts?");
        assert_eq!(act(&ask, Some("7")), Act::Answer { chat: "7".into(), question: "How many alerts?".into(), korean: false });
        assert_eq!(act(&ask, Some("8")), Act::Say { chat: "7".into(), text: NOT_CONNECTED.1, once: true });
        assert_eq!(act(&ask, None), Act::Say { chat: "7".into(), text: NOT_CONNECTED.1, once: true });
        // A group can hold anybody, also when it gets the alerts.
        assert_eq!(act(&said(-1, "supergroup", "How many alerts?"), Some("-1")), Act::Nothing);
        assert_eq!(act(&said(-1, "supergroup", "@ops_bot alerts?"), Some("-1")), Act::Say { chat: "-1".into(), text: GROUP_ONLY_ALERTS.1, once: true });
        // The console connects a chat that comes with a code and greets it.
        assert_eq!(act(&said(7, "private", "/start Ab12"), None), Act::Nothing);
        assert_eq!(act(&said(7, "private", "/start"), Some("7")), Act::Say { chat: "7".into(), text: HELP.1, once: false });
        // Bots and messages from before the service started stay without an answer.
        assert_eq!(decide(&ask, Some("7"), None, 1000 + MAX_QUESTION_AGE_SECS + 1), Act::Nothing);
        let mut bot = ask.clone();
        bot["message"]["from"]["is_bot"] = json!(true);
        assert_eq!(act(&bot, Some("7")), Act::Nothing);
        assert!(matches!(act(&said(7, "private", "알림 몇 건?"), Some("7")), Act::Answer { korean: true, .. }));
    }

    #[test]
    fn a_press_counts_only_from_the_connected_person() {
        let press = |chat: i64, kind: &str, from: i64, data: &str| {
            json!({ "update_id": 1, "callback_query": { "id": "p", "data": data, "from": { "id": from, "language_code": "en" },
                "message": { "message_id": 5, "date": 0, "chat": { "id": chat, "type": kind } } } })
        };
        let act = |u: &Value| decide(u, Some("7"), None, 9_999_999);
        let end = Act::EndPress { press: "p".into() };
        let shown = Act::Details { press: "p".into(), chat: "7".into(), alert: "abc1234567890def".into(), below: Some(5), korean: false };
        assert_eq!(act(&press(7, "private", 7, "detail:abc1234567890def")), shown);
        for refused in [
            press(8, "private", 8, "detail:abc1234567890def"),
            press(7, "private", 8, "detail:abc1234567890def"),
            press(-1, "supergroup", 7, "detail:abc1234567890def"),
            press(7, "private", 7, "detail:x' OR '1'='1"),
            press(7, "private", 7, "approve:abc1234567890def"),
        ] {
            assert_eq!(act(&refused), end);
        }
    }

    #[test]
    fn a_rich_answer_keeps_tables_lists_and_code() {
        let text = "## 알림 **요약**\n**712건** <b>\n- 하나\n- 둘\n\n| 이름 | 수 |\n|---|---|\n| a&b | 3 |\n끝\n```\nx < y\n```";
        assert_eq!(
            to_rich(text, None),
            "<h3>알림 요약</h3><p><b>712건</b> &lt;b&gt;</p><ul><li>하나</li><li>둘</li></ul>\
             <table bordered striped compact><tr><th>이름</th><th>수</th></tr><tr><td>a&amp;b</td><td>3</td></tr></table><p>끝</p><pre>x &lt; y</pre>"
        );
        assert_eq!(to_rich("```\nopen", None), "<pre>open</pre>");
        assert!(link_buttons("[알림](/operations/live)", None, true).is_empty());
        let buttons = link_buttons("[알림](/operations/live)", Some("https://console.example.com"), true);
        assert_eq!(buttons[0][0]["url"], "https://console.example.com/operations/live");
    }

    #[test]
    fn a_stranger_is_told_once_and_chats_keep_their_code() {
        let gateway = TelegramGateway::default();
        assert!(gateway.may_tell("7", 1000) && !gateway.may_tell("7", 1100) && gateway.may_tell("7", 1000 + TELL_AGAIN_AFTER_SECS));
        gateway.keep_chats(&json!([said(7, "private", "/start Ab12")]));
        gateway.keep_chats(&json!([said(8, "private", "hi"), said(7, "private", "hello")]));
        let kept = gateway.view.read().map(|v| v.chats.clone()).unwrap_or_default();
        assert_eq!(kept.iter().map(|c| (c["id"].as_str(), c["code"].as_str())).collect::<Vec<_>>(), [(Some("7"), Some("Ab12")), (Some("8"), None)]);
    }

    #[test]
    fn an_answer_is_formatted_for_telegram_and_stays_safe() {
        let text = "## 알림 **요약**\n**712건** <script> `vm-1`\n- [알림](/operations/alert-quality)\n| 이름 | 수 |\n|---|---|\n| a&b | 3 |\n끝 ** 표시";
        assert_eq!(
            to_html(text, None),
            "<b>알림 요약</b>\n<b>712건</b> &lt;script&gt; <code>vm-1</code>\n• 알림\n• a&amp;b · 3\n끝 ** 표시"
        );
        assert_eq!(links("[알림](/operations/alert-quality) [x](javascript:1)", Some("https://c.example")), "<a href=\"https://c.example/operations/alert-quality\">알림</a> x");
        assert_eq!(plain("<b>a</b> &lt;x&gt;"), "a <x>");
        let long = vec!["가".repeat(100); 80].join("\n");
        let parts = parts_of(&long);
        assert!(parts.len() == 3 && parts.iter().all(|p| p.chars().count() <= MAX_PART_CHARS));
        assert_eq!(parts.join("\n"), long);
    }
}
