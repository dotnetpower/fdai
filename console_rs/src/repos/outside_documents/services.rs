// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the documents of one web address, Notion, a space of Confluence or a site of SharePoint. It only reads.

use std::{collections::{HashMap, HashSet, VecDeque}, time::Duration};

use fdai_http_runtime::base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};

use super::{
    fetch::{parts, Caller, Got, Stop, MAX_BYTES},
    html,
};
use crate::repos::{governance, repository_documents::reader_escaped as escaped};

/// How many documents one source brings at most.
pub const MAX_PAGES: usize = 40;
const MAX_TEXT: usize = 256 * 1024;
const WHOLE_TIME: Duration = Duration::from_secs(180);
/// A page with less text than this is most likely drawn by a script, or asks for a sign-in.
const LEAST_TEXT: usize = 40;
const NOTION_VERSION: &str = "2026-03-11";
const GRAPH: &str = "https://graph.microsoft.com/v1.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Web,
    Notion,
    Confluence,
    SharePoint,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Web, Self::Notion, Self::Confluence, Self::SharePoint];

    pub fn id(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Notion => "notion",
            Self::Confluence => "confluence",
            Self::SharePoint => "sharepoint",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }
}

/// One place that FDAI reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: Kind,
    pub host: String,
    /// The path of a web page, the key of a space, or the path of a site. Empty for Notion.
    pub path: String,
    /// A folder of a SharePoint library.
    pub folder: String,
    /// Read the pages below a web page too.
    pub below: bool,
}

impl Place {
    /// Reads what a person typed: the address from a browser.
    pub fn parse(kind: &str, address: &str, folder: &str, below: bool) -> Result<Self, &'static str> {
        let kind = Kind::parse(kind).ok_or("source_kind_unknown")?;
        let place = |host: String, path: String| Self { kind, host, path, folder: String::new(), below: false };
        if kind == Kind::Notion {
            return Ok(place("api.notion.com".into(), String::new()));
        }
        let (host, path) = parts(address).ok_or("source_address_invalid")?;
        let names: Vec<&str> = path.split(['?', '#']).next().unwrap_or("").split('/').filter(|part| !part.is_empty()).collect();
        match kind {
            Kind::Confluence => {
                let key = names.iter().position(|part| *part == "spaces").and_then(|at| names.get(at + 1)).map(|key| key.replace("%7E", "~").replace("%7e", "~"));
                let key = key.filter(|key| key.len() <= 255 && key.chars().all(|c| c.is_ascii_alphanumeric() || "~_-.".contains(c)));
                match key {
                    Some(key) if host.ends_with(".atlassian.net") => Ok(place(host, key)),
                    _ => Err("source_space_invalid"),
                }
            }
            Kind::SharePoint => {
                let folder = folder.trim().trim_matches('/').to_string();
                let is_fine = |part: &str| !part.is_empty() && part != "." && part != ".." && !part.chars().any(|c| c.is_control() || "\\?#%:*\"<>|".contains(c));
                if !folder.is_empty() && (folder.len() > 300 || !folder.split('/').all(is_fine)) {
                    return Err("source_folder_invalid");
                }
                let site = match names.as_slice() {
                    [kind @ ("sites" | "teams"), name, ..] if name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.%".contains(c)) => format!("/{kind}/{name}"),
                    _ => return Err("source_site_invalid"),
                };
                if !host.ends_with(".sharepoint.com") || host.contains("-admin.") {
                    return Err("source_site_invalid");
                }
                Ok(Self { folder, ..place(host, site) })
            }
            _ if holds_a_key(&path) => Err("source_address_has_key"),
            _ => Ok(Self { below, ..place(host, path) }),
        }
    }

    /// The address that a person opens.
    pub fn address(&self) -> String {
        match self.kind {
            Kind::Notion => String::from("https://www.notion.so"),
            Kind::Confluence => format!("https://{}/wiki/spaces/{}", self.host, self.path),
            Kind::Web | Kind::SharePoint => format!("https://{}{}", self.host, self.path),
        }
    }

    fn caller(&self, sign_in: &str, instead: Option<&str>) -> Caller {
        let headers = match self.kind {
            Kind::Web => Vec::new(),
            Kind::Notion => vec![("authorization", format!("Bearer {sign_in}")), ("notion-version", NOTION_VERSION.to_string())],
            Kind::Confluence => vec![("authorization", format!("Basic {}", STANDARD.encode(sign_in)))],
            Kind::SharePoint => vec![("authorization", format!("Bearer {sign_in}"))],
        };
        Caller { headers, instead: instead.map(String::from) }
    }
}

/// One document. `text` is `None` when the stored copy is still the same.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub key: String,
    pub title: String,
    pub link: String,
    pub version: String,
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    /// The name that the place gives itself.
    pub name: String,
    pub pages: Vec<Page>,
    /// Documents that were found and not read: too large, empty, or in a form without text.
    pub left_out: usize,
    /// There are more than one source may bring.
    pub more: bool,
}

/// The stored version of each document.
pub type Known = HashMap<String, String>;

pub async fn read(place: &Place, sign_in: &str, instead: Option<&str>, known: &Known) -> Result<Reading, &'static str> {
    let caller = place.caller(sign_in, instead);
    let reading = async {
        match place.kind {
            Kind::Web => web(place, &caller).await,
            Kind::Notion => notion(&caller, known).await,
            Kind::Confluence => confluence(place, &caller).await,
            Kind::SharePoint => sharepoint(place, &caller, known).await,
        }
    };
    tokio::time::timeout(WHOLE_TIME, reading).await.map_err(|_| "source_too_slow")?
}

fn hash(text: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(text.as_bytes()).chars().take(16).collect()
}

fn cut(text: &str) -> String {
    let mut end = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/* ---------- A web address ---------- */

/// Whether the part after `?` may open a page by itself, as in a shared link. It would stand on the screen and in
/// answers, so such an address is not taken.
fn holds_a_key(path: &str) -> bool {
    const NAMES: [&str; 10] = ["sig", "code", "sas", "pwd", "auth", "jwt", "sid", "session", "ticket", "otp"];
    const PARTS: [&str; 6] = ["signature", "token", "secret", "passw", "credential", "authkey"];
    let Some((_, query)) = path.split_once('?') else { return false };
    query.split(['&', ';']).any(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or(("", pair));
        let name = name.to_ascii_lowercase();
        // `spaceKey=OPS` names a space and is no key.
        let is_named = NAMES.contains(&name.as_str()) || PARTS.iter().any(|part| name.contains(part)) || name.contains('%') || (name.ends_with("key") && (name.ends_with("apikey") || value.len() >= 8));
        let is_random = value.len() >= 24 && !value.contains(['+', ' ']) && value.contains(|c: char| c.is_ascii_digit()) && value.contains(|c: char| c.is_ascii_alphabetic());
        !value.is_empty() && (is_named || is_random)
    })
}

/// An address on a page, as a path of the same host. Others are left out.
fn on_this_host(link: &str, host: &str, at: &str) -> Option<String> {
    let link = link.trim().split('#').next()?;
    let here = at.split('?').next().unwrap_or("/");
    let path = if let Some(rest) = link.strip_prefix("https://") {
        let (other, _) = rest.split_once('/').unwrap_or((rest, ""));
        if !other.eq_ignore_ascii_case(host) {
            return None;
        }
        rest[other.len()..].to_string()
    } else if link.starts_with("//") || link.is_empty() || link.split('/').next().is_some_and(|first| first.contains(':')) {
        return None;
    } else if link.starts_with('/') {
        link.to_string()
    } else {
        format!("{}/{link}", here.rsplit_once('/').map_or("", |(folder, _)| folder))
    };
    let path = path.split('?').next()?;
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            ".." => { parts.pop(); }
            "." | "" => {}
            part => parts.push(part),
        }
    }
    let clean = format!("/{}{}", parts.join("/"), if path.ends_with('/') && !parts.is_empty() { "/" } else { "" });
    (!clean.chars().any(|c| c.is_control() || c.is_whitespace())).then_some(clean)
}

/// Whether a path lies below the page that was named, and can be a page.
fn is_below(path: &str, root: &str) -> bool {
    let root = root.split('?').next().unwrap_or("/");
    let last = root.rsplit('/').next().unwrap_or("");
    let folder = if last.contains('.') { root.rsplit_once('/').map_or("", |(folder, _)| folder) } else { root.trim_end_matches('/') };
    let name = path.rsplit('/').next().unwrap_or("");
    let is_page = name.rsplit_once('.').is_none_or(|(_, kind)| ["html", "htm", "md", "txt", "aspx", "php"].contains(&kind.to_ascii_lowercase().as_str()) || kind.len() > 4);
    path != root && is_page && path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

/// A page, also when it stands at a slightly different address of the same host.
async fn open(caller: &Caller, host: &str, path: &str) -> Result<(String, Got), &'static str> {
    let mut path = path.to_string();
    for _ in 0..4 {
        match caller.get(&format!("https://{host}{path}")).await {
            Ok(got) => return Ok((path, got)),
            Err(Stop::Moved(to)) => {
                let is_sign_in = ["login", "signin", "sign-in", "oauth", "saml"].iter().any(|word| to.to_ascii_lowercase().contains(word));
                let query = to.split_once('?').map_or(String::new(), |(_, query)| format!("?{}", query.split('#').next().unwrap_or("")));
                path = match on_this_host(&to, host, &path) {
                    Some(next) if !is_sign_in => format!("{next}{query}"),
                    _ => return Err(if is_sign_in { "source_needs_sign_in" } else { "source_moved" }),
                };
            }
            Err(stop) => return Err(stop.code()),
        }
    }
    Err("source_moved")
}

/// Reading a file takes the processor for a while, so it has a thread of its own.
async fn text_of(body: Vec<u8>, form: &str) -> Option<(Option<String>, String)> {
    let form = form.to_string();
    tokio::task::spawn_blocking(move || governance::text_of_file(&body, &form)).await.ok()?.ok()
}

async fn page_of(got: &Got, path: &str) -> Result<html::Page, &'static str> {
    if got.kind.contains("pdf") || got.body.starts_with(b"%PDF-") {
        let (title, text) = text_of(got.body.clone(), "pdf").await.ok_or("source_unreadable")?;
        return Ok(html::Page { title: title.unwrap_or_default(), text, links: Vec::new() });
    }
    let raw = String::from_utf8_lossy(&got.body);
    if raw.matches('\u{fffd}').count() * 50 > raw.chars().count() {
        return Err("source_unreadable");
    }
    let is_html = got.kind.contains("html") || raw.trim_start().get(..9).is_some_and(|start| start.eq_ignore_ascii_case("<!doctype")) || raw.trim_start().get(..5).is_some_and(|start| start.eq_ignore_ascii_case("<html"));
    if is_html {
        return Ok(html::read(&raw));
    }
    if !(got.kind.starts_with("text/") || got.kind.contains("markdown") || got.kind.is_empty()) {
        return Err("source_unreadable");
    }
    let title = raw.lines().take(40).find_map(|line| line.trim().strip_prefix("# ")).map(str::trim).unwrap_or_default();
    Ok(html::Page { title: title.to_string(), text: raw.trim().to_string(), links: Vec::new() })
        .map(|page| if page.title.is_empty() { html::Page { title: path.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string(), ..page } } else { page })
}

async fn web(place: &Place, caller: &Caller) -> Result<Reading, &'static str> {
    let mut reading = Reading::default();
    let (mut waiting, mut seen) = (VecDeque::from([place.path.clone()]), HashSet::from([place.path.clone()]));
    while let Some(asked) = waiting.pop_front() {
        let is_first = asked == place.path;
        if reading.pages.len() == MAX_PAGES {
            reading.more = true;
            break;
        }
        let opened = match open(caller, &place.host, &asked).await {
            Ok((path, got)) => page_of(&got, &path).await.map(|page| (page, path)),
            Err(code) => Err(code),
        };
        let (page, path) = match opened {
            Ok(opened) => opened,
            Err(code) if is_first => return Err(code),
            // Without these the other pages would go missing for no reason of their own.
            Err(code @ ("source_busy" | "source_unreachable")) => return Err(code),
            Err(_) => { reading.left_out += 1; continue }
        };
        if place.below {
            for link in page.links.iter().filter_map(|link| on_this_host(link, &place.host, &path)).filter(|link| is_below(link, &place.path)) {
                if seen.len() < MAX_PAGES * 5 && seen.insert(link.clone()) {
                    waiting.push_back(link);
                }
            }
        }
        if page.text.chars().count() < LEAST_TEXT {
            if is_first && !place.below {
                return Err("source_empty");
            }
            reading.left_out += 1;
            continue;
        }
        // A redirect can lead to an address that opens by itself. The one that was asked for is shown then.
        let link = format!("https://{}{}", place.host, if holds_a_key(&path) { &asked } else { &path });
        let title = if page.title.is_empty() { link.clone() } else { page.title };
        if reading.name.is_empty() {
            reading.name.clone_from(&title);
        }
        reading.pages.push(Page { key: asked, title, link, version: hash(&page.text), text: Some(cut(&page.text)) });
    }
    if reading.pages.is_empty() { Err("source_empty") } else { Ok(reading) }
}

/* ---------- Notion ---------- */

fn notion_title(page: &Value) -> String {
    let title = page["properties"].as_object().into_iter().flatten().find(|(_, one)| one["type"] == "title").map(|(_, one)| &one["title"]);
    title.and_then(Value::as_array).into_iter().flatten().map(|part| text(part, "plain_text")).collect()
}

/// The pages that were shared with the integration. Which ones these are is chosen in Notion.
async fn notion(caller: &Caller, known: &Known) -> Result<Reading, &'static str> {
    let mut reading = Reading { name: String::from("Notion"), ..Reading::default() };
    let mut asked = json!({ "filter": { "property": "object", "value": "page" }, "sort": { "timestamp": "last_edited_time", "direction": "descending" }, "page_size": 50 });
    let found = caller.json("https://api.notion.com/v1/search", Some(&asked)).await?;
    let mut pages = found["results"].as_array().cloned().unwrap_or_default();
    if pages.len() < MAX_PAGES && found["has_more"] == true {
        asked["start_cursor"] = found["next_cursor"].clone();
        let more = caller.json("https://api.notion.com/v1/search", Some(&asked)).await?;
        reading.more = more["has_more"] == true;
        pages.extend(more["results"].as_array().cloned().unwrap_or_default());
    } else {
        reading.more = found["has_more"] == true;
    }
    for page in pages.iter().filter(|page| page["in_trash"] != true && page["archived"] != true) {
        if reading.pages.len() == MAX_PAGES {
            reading.more = true;
            break;
        }
        let id = text(page, "id");
        if id.len() > 40 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') || id.is_empty() {
            continue;
        }
        let version = text(page, "last_edited_time").to_string();
        let title = Some(notion_title(page)).filter(|title| !title.trim().is_empty());
        let link = Some(text(page, "url")).filter(|url| url.starts_with("https://")).map_or_else(|| format!("https://www.notion.so/{}", id.replace('-', "")), String::from);
        let mut one = Page { key: id.to_string(), title: title.unwrap_or_else(|| String::from("Notion")), link, version, text: None };
        if one.version.is_empty() || known.get(id) != Some(&one.version) {
            let body = caller.json(&format!("https://api.notion.com/v1/pages/{id}/markdown"), None).await;
            let body = match body {
                Ok(body) => text(&body, "markdown").trim().to_string(),
                // One page that was taken back in this moment does not stop the others.
                Err("source_not_found") => String::new(),
                Err(code) => return Err(code),
            };
            if body.is_empty() {
                reading.left_out += 1;
                continue;
            }
            one.text = Some(cut(&body));
        }
        reading.pages.push(one);
    }
    if reading.pages.is_empty() { Err("source_nothing_shared") } else { Ok(reading) }
}

/* ---------- Confluence ---------- */

async fn confluence(place: &Place, caller: &Caller) -> Result<Reading, &'static str> {
    let base = format!("https://{}/wiki", place.host);
    let spaces = caller.json(&format!("{base}/api/v2/spaces?keys={}", escaped(&place.path)), None).await?;
    let space = &spaces["results"][0];
    let id = space["id"].as_str().map(String::from).or_else(|| space["id"].as_u64().map(|id| id.to_string())).filter(|id| id.chars().all(|c| c.is_ascii_digit())).ok_or("source_space_unknown")?;
    let found = caller.json(&format!("{base}/api/v2/spaces/{id}/pages?status=current&body-format=storage&sort=-modified-date&limit={MAX_PAGES}"), None).await?;
    let mut reading = Reading { name: text(space, "name").to_string(), more: !text(&found["_links"], "next").is_empty(), ..Reading::default() };
    for page in found["results"].as_array().into_iter().flatten() {
        let body = html::read(text(&page["body"]["storage"], "value")).text;
        let key = page["id"].as_str().map_or_else(|| page["id"].to_string(), String::from);
        if body.chars().count() < LEAST_TEXT {
            reading.left_out += 1;
            continue;
        }
        let link = Some(text(&page["_links"], "webui")).filter(|link| link.starts_with('/')).map_or_else(|| place.address(), |link| format!("{base}{link}"));
        reading.pages.push(Page { key, title: text(page, "title").to_string(), link, version: page["version"]["number"].to_string(), text: Some(cut(&body)) });
    }
    if reading.pages.is_empty() { Err("source_empty") } else { Ok(reading) }
}

/* ---------- SharePoint ---------- */

async fn sharepoint(place: &Place, caller: &Caller, known: &Known) -> Result<Reading, &'static str> {
    let site = caller.json(&format!("{GRAPH}/sites/{}:{}?$select=id,displayName", place.host, place.path), None).await?;
    let id = Some(text(&site, "id")).filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || ",.-_".contains(c))).ok_or("source_unreadable")?;
    let folder: String = place.folder.split('/').filter(|part| !part.is_empty()).map(|part| format!("/{}", escaped(part))).collect();
    let root = if folder.is_empty() { String::from("root") } else { format!("root:{folder}:") };
    let mut reading = Reading { name: text(&site, "displayName").to_string(), ..Reading::default() };
    let mut folders = VecDeque::from([(root, 0)]);
    while let Some((at, depth)) = folders.pop_front() {
        let listed = caller.json(&format!("{GRAPH}/sites/{id}/drive/{at}/children?$select=id,name,size,eTag,webUrl,file,folder&$top=200"), None).await;
        let listed = listed.map_err(|code| if code == "source_not_found" && depth == 0 { "source_folder_unknown" } else { code })?;
        reading.more |= listed["@odata.nextLink"].is_string();
        for item in listed["value"].as_array().into_iter().flatten() {
            let key = text(item, "id");
            if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || "!-_.".contains(c)) {
                continue;
            }
            if item["folder"].is_object() {
                if depth < 4 && folders.len() < 60 {
                    folders.push_back((format!("items/{key}"), depth + 1));
                } else {
                    reading.more = true;
                }
                continue;
            }
            let (stem, form) = text(item, "name").rsplit_once('.').unwrap_or((text(item, "name"), ""));
            let form = form.to_ascii_lowercase();
            if !["md", "txt", "docx", "pptx", "pdf"].contains(&form.as_str()) {
                continue;
            }
            if reading.pages.len() == MAX_PAGES {
                reading.more = true;
                return Ok(reading);
            }
            let mut one = Page { key: key.to_string(), title: stem.to_string(), link: text(item, "webUrl").to_string(), version: text(item, "eTag").to_string(), text: None };
            if one.version.is_empty() || known.get(key) != Some(&one.version) {
                let body = if item["size"].as_u64().is_some_and(|size| size > MAX_BYTES as u64) { None } else { download(caller, &format!("{GRAPH}/sites/{id}/drive/items/{key}/content")).await? };
                let read = match body {
                    Some(body) => text_of(body, &form).await,
                    None => None,
                };
                let Some((_, body)) = read.filter(|(_, body)| !body.trim().is_empty()) else {
                    reading.left_out += 1;
                    continue;
                };
                one.text = Some(cut(&body));
            }
            reading.pages.push(one);
        }
    }
    if reading.pages.is_empty() { Err("source_empty") } else { Ok(reading) }
}

/// A file. Graph answers with an address that already holds the right to read it, so the sign-in is not sent there.
async fn download(caller: &Caller, address: &str) -> Result<Option<Vec<u8>>, &'static str> {
    let got = match caller.get(address).await {
        Err(Stop::Moved(to)) => {
            let host = to.strip_prefix("https://").and_then(|rest| rest.split(['/', '?']).next()).unwrap_or_default();
            if !host.ends_with(".sharepoint.com") {
                return Err("source_moved");
            }
            Caller { instead: caller.instead.clone(), ..Caller::default() }.get(&to).await
        }
        got => got,
    };
    match got {
        Ok(got) => Ok(Some(got.body)),
        Err(Stop::Because("source_too_large" | "source_not_found")) => Ok(None),
        Err(stop) => Err(stop.code()),
    }
}

#[cfg(test)]
#[path = "services_tests.rs"]
mod tests;
