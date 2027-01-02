// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks the `az` commands of an answer before somebody copies them: whether the command and its options
//! exist, whether a needed option is missing, and whether FDAI knows the named resource. Nothing is run.
//!
//! The list was written from the command table of an installed Azure CLI (`azure.cli.core`) and from the public
//! tree of extension commands (<https://aka.ms/azExtCmdTree>), whose options are not known and not judged. The
//! file holds the version, then all option names, then one line for each command: its name, a tab, and its
//! options as base-36 numbers. Commas join the names of one parameter, `!` marks a required one, and `*` stands
//! for options that are not known.

use crate::{resource_index::groups_of_names, AppState};
use axum::{extract::State, http::StatusCode, response::{IntoResponse, Response}, Json};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::{BTreeSet, HashMap}, io::Read, sync::LazyLock};

static PACKED: &[u8] = include_bytes!("../../../assets/data/az-commands.txt.gz");
static TEXT: LazyLock<String> = LazyLock::new(|| {
    let mut text = String::new();
    // A file that cannot be read leaves the list empty, and then nothing is judged.
    let _ = flate2::read::GzDecoder::new(PACKED).read_to_string(&mut text);
    text
});

/// One parameter: all names of its option, and whether the command needs it.
type Parameter = (Vec<&'static str>, bool);

struct Known {
    version: &'static str,
    options: Vec<&'static str>,
    commands: HashMap<&'static str, &'static str>,
}

static KNOWN: LazyLock<Known> = LazyLock::new(|| {
    let mut lines = TEXT.lines();
    let version = lines.next().unwrap_or_default();
    let options = lines.next().unwrap_or_default().split(' ').collect();
    Known { version, options, commands: lines.filter_map(|line| line.split_once('\t')).collect() }
});

/// Every command takes these, with `true` when a value follows.
const COMMON: [(&str, bool); 9] = [("--help", false), ("-h", false), ("--debug", false), ("--verbose", false), ("--only-show-errors", false), ("--output", true), ("-o", true), ("--query", true), ("--subscription", true)];
const MOST_BLOCKS: usize = 40;
const MOST_CHARS: usize = 20_000;
const MOST_COMMANDS: usize = 30;

/// Commands with one more word, such as `az vm start`, whose `--name` is a resource of the inventory.
const OF_A_RESOURCE: [&str; 33] = [
    "vm", "vmss", "aks", "webapp", "functionapp", "logicapp", "appservice plan", "storage account", "keyvault", "network nsg", "network vnet", "network public-ip",
    "network lb", "network application-gateway", "network nic", "network private-endpoint", "network nat gateway", "network firewall", "sql server", "redis", "acr", "containerapp",
    "postgres flexible-server", "mysql flexible-server", "cosmosdb", "disk", "snapshot", "identity", "cognitiveservices account", "eventhubs namespace", "servicebus namespace", "apim", "monitor log-analytics workspace",
];
/// The same, also for everything below it: `az webapp config appsettings set --name` still names the app.
const ALSO_BELOW: [&str; 3] = ["webapp", "functionapp", "logicapp"];

fn parameters(packed: &str) -> Option<Vec<Parameter>> {
    (packed != "*").then(|| {
        packed
            .split(' ')
            .filter(|one| !one.is_empty())
            .map(|one| {
                let (names, needed) = one.strip_suffix('!').map_or((one, false), |names| (names, true));
                let names = names.split(',').filter_map(|at| KNOWN.options.get(usize::from_str_radix(at, 36).ok()?).copied()).collect();
                (names, needed)
            })
            .collect()
    })
}

/// A word of a command line. `open` means that the shell fills in a part of it, so its value is not known here.
#[derive(Clone, Debug, PartialEq)]
struct Word {
    text: String,
    open: bool,
}

/// The `az` commands of a shell block, each as its words after `az`. A command inside `$(...)` counts as its own.
fn commands_in(block: &str) -> Vec<Vec<Word>> {
    let mut found = Vec::new();
    let mut rest = vec![block.replace("\\\r\n", " ").replace("\\\n", " ").replace("`\n", " ")];
    while let Some(mut text) = rest.pop() {
        while let Some((from, to)) = inner_command(&text) {
            rest.push(text[from + 2..to].to_string());
            text.replace_range(from..=to, "$INNER");
        }
        let mut words: Vec<Word> = Vec::new();
        for part in split(&text) {
            match part {
                Some(word) => words.push(word),
                None => found.extend(az_of(std::mem::take(&mut words))),
            }
        }
        found.extend(az_of(words));
    }
    found.truncate(MOST_COMMANDS);
    found
}

/// Where the first `$(...)` starts and ends.
fn inner_command(text: &str) -> Option<(usize, usize)> {
    let from = text.find("$(")?;
    let mut depth = 0_u32;
    for (at, c) in text[from..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some((from, from + at));
                }
            }
            _ => {}
        }
    }
    None
}

fn az_of(words: Vec<Word>) -> Option<Vec<Word>> {
    // `sudo az`, `time az` and `NAME=value az` are commands too, and `echo az` is none.
    let at = words.iter().position(|word| word.text == "az")?;
    let before = |word: &Word| ["$", ">", "sudo", "time", "!", "then", "do", "if", "else", "while"].contains(&word.text.as_str()) || word.text.contains('=');
    (words[..at].iter().all(before) && words.len() > at + 1).then(|| words[at + 1..].to_vec())
}

/// The words of a shell text. `None` stands where another command starts.
fn split(text: &str) -> Vec<Option<Word>> {
    let mut out = Vec::new();
    let mut word = String::new();
    let (mut quote, mut open, mut started) = (None, false, false);
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let next = chars.get(at + 1).copied();
        let mut ends = None;
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"') | None, '\\') if next.is_some() => {
                word.push(chars[at + 1]);
                started = true;
                at += 1;
            }
            (Some('"') | None, '$') => {
                open = true;
                started = true;
                word.push(c);
            }
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, '|' | ';' | '&' | '\n' | '(' | ')') => ends = Some(true),
            (None, c) if c.is_whitespace() => ends = Some(false),
            (None, '#') if !started => {
                while chars.get(at + 1).is_some_and(|c| *c != '\n') {
                    at += 1;
                }
            }
            (_, c) => {
                word.push(c);
                started = true;
            }
        }
        if let Some(another) = ends {
            if started {
                let held = std::mem::take(&mut word);
                open |= is_placeholder(&held);
                out.push(Some(Word { text: held, open }));
            }
            (word, open, started) = (String::new(), false, false);
            if another {
                out.push(None);
            }
        }
        at += 1;
    }
    if started {
        open |= is_placeholder(&word);
        out.push(Some(Word { text: word, open }));
    }
    out
}

fn is_placeholder(text: &str) -> bool {
    (text.contains('<') && text.contains('>')) || text.contains('{') && text.contains('}') || text.starts_with('[') && text.ends_with(']')
}

#[derive(Debug, PartialEq)]
enum Finding {
    NoCommand { said: String, near: Option<String> },
    NoOption { said: String, near: Option<String> },
    Needed(String),
    Fill(String),
    NoGroup(String),
    NoResource(String),
    OtherGroup { name: String, groups: Vec<String> },
}

/// The words that name the target, when the command works on something that exists already.
struct Target {
    name: Option<String>,
    group: Option<String>,
}

/// How many letters differ. Two letters in the wrong order count as one.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let mut least = (rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1])).min(rows[i - 1][j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

fn nearest<'a>(said: &str, all: impl Iterator<Item = &'a str>) -> Option<String> {
    // In a command only its last word counts, or `stop` would be taken for `show`.
    let most = (said.rsplit(' ').next().unwrap_or(said).chars().count() / 4).clamp(1, 3);
    let part_of = |one: &str| one.len() > 4 && said.len() > 4 && (one.starts_with(said) || said.starts_with(one));
    all.map(|one| (if part_of(one) { 0 } else { distance(said, one) }, one)).filter(|(far, _)| *far <= most).min().map(|(_, one)| one.to_string())
}

/// What is wrong with one command, and the resource that it names.
fn judge(words: &[Word]) -> (Vec<Finding>, Target) {
    let none = Target { name: None, group: None };
    let path: Vec<&str> = words.iter().take_while(|w| !w.text.starts_with('-') && !w.open).map(|w| w.text.as_str()).collect();
    if path.is_empty() || KNOWN.commands.is_empty() {
        return (Vec::new(), none);
    }
    let known = (1..=path.len()).rev().map(|n| path[..n].join(" ")).find_map(|name| KNOWN.commands.get_key_value(name.as_str()));
    let Some((name, packed)) = known else {
        // Only the part that exists is compared, so the offered command is of the same group.
        let is_group = |prefix: &str| KNOWN.commands.keys().any(|known| known.strip_prefix(prefix).is_some_and(|rest| rest.starts_with(' ')));
        if is_group(&path.join(" ")) {
            return (Vec::new(), none); // `az vm --help` asks about a group
        }
        let said = path.iter().take(4).copied().collect::<Vec<_>>().join(" ");
        let good = (1..path.len()).rev().map(|n| path[..n].join(" ")).find(|prefix| is_group(prefix)).unwrap_or_default();
        let near = nearest(&said, KNOWN.commands.keys().copied().filter(|known| known.starts_with(&good)));
        return (vec![Finding::NoCommand { said: format!("az {said}"), near: near.map(|near| format!("az {near}")) }], none);
    };
    let Some(parameters) = parameters(packed) else { return (Vec::new(), none) };
    let mut findings = Vec::new();
    let mut used: BTreeSet<&str> = BTreeSet::new();
    let mut target = Target { name: None, group: None };
    let rest = &words[name.split(' ').count()..];
    let mut helps = false;
    let mut is_value_of_query = false;
    for (at, word) in rest.iter().enumerate() {
        if word.open && !word.text.starts_with("--") && word.text.contains('<') && !is_value_of_query {
            let said = Finding::Fill(word.text.clone());
            if !findings.contains(&said) {
                findings.push(said);
            }
        }
        is_value_of_query = false;
        let is_option = word.text.starts_with("--") && word.text.len() > 2
            || word.text.len() == 2 && word.text.starts_with('-') && word.text.chars().nth(1).is_some_and(char::is_alphabetic);
        if !is_option {
            continue;
        }
        let said = word.text.split('=').next().unwrap_or_default();
        helps |= ["--help", "-h"].contains(&said);
        if let Some((common, _)) = COMMON.iter().find(|(common, _)| *common == said) {
            used.insert(common);
            is_value_of_query = said == "--query";
            continue;
        }
        let all = || parameters.iter().flat_map(|(names, _)| names.iter().copied());
        // The CLI also takes the start of an option when only one fits.
        let started: BTreeSet<&str> = all().filter(|one| said.len() > 3 && one.starts_with(said)).collect();
        let found = all().find(|one| *one == said).or_else(|| (started.len() == 1).then(|| started.first().copied()).flatten());
        let Some(found) = found else {
            let near = nearest(said, all().filter(|one| one.starts_with("--")));
            findings.push(Finding::NoOption { said: said.to_string(), near });
            continue;
        };
        used.insert(found);
        let value = rest.get(at + 1).filter(|next| !next.open && !next.text.starts_with('-')).map(|next| next.text.clone());
        let is = |wanted: &str| parameters.iter().any(|(names, _)| names.contains(&found) && names.contains(&wanted));
        if is("--resource-group") {
            target.group = value;
        } else if is("--name") {
            target.name = value;
        }
    }
    if !helps && !used.contains("--ids") {
        for (names, _) in parameters.iter().filter(|(names, needed)| *needed && !names.iter().any(|one| used.contains(one))) {
            let longest = names.iter().max_by_key(|one| one.len()).copied().unwrap_or_default();
            findings.push(Finding::Needed(longest.to_string()));
        }
    }
    let (above, verb) = name.rsplit_once(' ').unwrap_or(("", name));
    let names_a_resource = OF_A_RESOURCE.contains(&above) || ALSO_BELOW.iter().any(|one| name.starts_with(&format!("{one} ")));
    let makes_it = name.split(' ').any(|word| word == "create") || ["check-name", "restore", "recover", "purge", "up", "import", "copy"].contains(&verb);
    if makes_it || !names_a_resource {
        target.name = None;
    }
    if name.starts_with("group ") || name.starts_with("deployment ") && makes_it {
        target.group = None;
    }
    (findings, target)
}

/// Adds what the inventory says. Without a complete inventory nothing is claimed.
fn compare(target: &Target, places: Option<&HashMap<String, BTreeSet<String>>>, findings: &mut Vec<Finding>) {
    let Some(places) = places else { return };
    let groups = |name: &str| places.get(&name.to_ascii_lowercase());
    if let Some(name) = &target.name {
        match (groups(name), &target.group) {
            (None, _) => return findings.push(Finding::NoResource(name.clone())),
            (Some(held), Some(group)) if !held.is_empty() && !held.contains(&group.to_ascii_lowercase()) => {
                return findings.push(Finding::OtherGroup { name: name.clone(), groups: held.iter().cloned().collect() });
            }
            _ => {}
        }
    }
    if let Some(group) = target.group.as_ref().filter(|group| !places.contains_key(&format!("group:{}", group.to_ascii_lowercase()))) {
        findings.push(Finding::NoGroup(group.clone()));
    }
}

/// `wrong` would fail. The others need a look before the command is run.
fn words_of(finding: &Finding) -> Value {
    let near = |near: &Option<String>, language: &str| near.as_ref().map_or(String::new(), |near| if language == "ko" { format!(" {near}일 수 있습니다.") } else { format!(" It may be {near}.") });
    let (wrong, ko, en) = match finding {
        Finding::NoCommand { said, near: n } => (true, format!("{said} 명령은 Azure CLI에 없습니다.{}", near(n, "ko")), format!("The Azure CLI has no command {said}.{}", near(n, "en"))),
        Finding::NoOption { said, near: n } => (true, format!("이 명령에는 {said} 옵션이 없습니다.{}", near(n, "ko")), format!("This command has no option {said}.{}", near(n, "en"))),
        Finding::Needed(option) => (true, format!("필요한 옵션 {option}이 빠졌습니다."), format!("The needed option {option} is missing.")),
        Finding::Fill(value) => (false, format!("{value} 자리에 실제 값을 넣으세요."), format!("Put the real value in place of {value}.")),
        Finding::NoGroup(group) => (false, format!("FDAI가 관제하는 범위에 리소스 그룹 {group}이 없습니다."), format!("FDAI does not know a resource group {group} in its monitored scope.")),
        Finding::NoResource(name) => (false, format!("FDAI가 관제하는 범위에 {name} 리소스가 없습니다."), format!("FDAI does not know a resource {name} in its monitored scope.")),
        Finding::OtherGroup { name, groups } => (false, format!("{name} 리소스는 {} 그룹에 있습니다.", groups.join(", ")), format!("{name} is in the resource group {}.", groups.join(", "))),
    };
    json!({ "wrong": wrong, "ko": ko, "en": en })
}

#[derive(Deserialize)]
pub(super) struct Asked {
    blocks: Vec<String>,
}

pub(super) async fn check(State(state): State<AppState>, Json(asked): Json<Asked>) -> Response {
    if asked.blocks.len() > MOST_BLOCKS || asked.blocks.iter().any(|block| block.len() > MOST_CHARS) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "invalid_request" }))).into_response();
    }
    let judged: Vec<Vec<(Vec<Finding>, Target)>> = asked.blocks.iter().map(|block| commands_in(block).iter().map(|words| judge(words)).collect()).collect();
    let targets = || judged.iter().flatten().map(|(_, target)| target);
    let names: BTreeSet<String> = targets().filter_map(|t| t.name.as_ref()).map(|name| name.to_ascii_lowercase()).collect();
    let groups: BTreeSet<String> = targets().filter_map(|t| t.group.as_ref()).map(|group| group.to_ascii_lowercase()).collect();
    let places = if names.is_empty() && groups.is_empty() { None } else { groups_of_names(&state.db, &names, &groups).await };
    let notes: Vec<Value> = judged
        .into_iter()
        .map(|block| {
            let mut said: Vec<Value> = Vec::new();
            let checked = block.len();
            for (mut findings, target) in block {
                // A command that does not exist needs no second remark about its target.
                if !findings.iter().any(|f| matches!(f, Finding::NoCommand { .. })) {
                    compare(&target, places.as_ref(), &mut findings);
                }
                for words in findings.iter().map(words_of) {
                    if !said.contains(&words) {
                        said.push(words);
                    }
                }
            }
            said.sort_by_key(|words| words["wrong"] != true);
            json!({ "commands": checked, "notes": said })
        })
        .collect();
    Json(json!({ "blocks": notes, "cli_version": KNOWN.version })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(block: &str) -> Vec<String> {
        commands_in(block).iter().flat_map(|words| judge(words).0).map(|finding| words_of(&finding)["en"].as_str().unwrap_or_default().to_string()).collect()
    }

    fn target(block: &str) -> (Option<String>, Option<String>) {
        let words = commands_in(block);
        let target = judge(&words[0]).1;
        (target.name, target.group)
    }

    #[test]
    fn a_right_command_gets_no_remark() {
        for good in [
            "az vm start -g rg-app -n vm-1",
            "az vm start --ids $(az vm list -g rg-app --query \"[].id\" -o tsv)",
            "az network nsg rule create \\\n  --resource-group rg-app --nsg-name nsg-1 \\\n  --name deny-22 --priority 100 --access Deny",
            "# az vm strat\naz webapp config appsettings set -g rg-app -n web-1 --settings A=1 B=\"two words\"",
            "az vm list | jq '.[].name'; az group list -o table",
            "az vm --help",
            "az account set --subscription 1",
            "az vm create -g a -n b --image Ubuntu2404 --public-ip-sku Standard --nsg-rule SSH",
            "az vm run-command invoke -g rg-app -n vm-1 --scripts 'first\naz vm strat\nlast' --command-id RunShellScript",
            "az role assignment create --assignee $(az identity show -g rg-app -n id-1 --query principalId -o tsv) --role Reader --scope $ID",
            "$ az vm start -g rg-app -n vm-1  # starts it",
            "az monitor app-insights query --anything x",
            "echo az vm strat",
            "az rest --method get --url \"https://management.azure.com/subscriptions?api-version=2021-04-01\"",
            "RG=rg-app az vm list -g $RG",
            "az vm list --query \"[?name<'b' && name>'a']\"",
        ] {
            assert_eq!(said(good), Vec::<String>::new(), "{good}");
        }
    }

    #[test]
    fn a_wrong_command_says_what_is_wrong_and_what_may_be_meant() {
        assert_eq!(said("az vm strat -g a -n b"), ["The Azure CLI has no command az vm strat. It may be az vm start."]);
        assert_eq!(said("az vm start -g a -n b --resource-groop c"), ["This command has no option --resource-groop. It may be --resource-group."]);
        assert_eq!(said("az network nsg rule create -g a --nsg-name b --name c"), ["The needed option --priority is missing."]);
        assert_eq!(said("az vm start -g <group> -n vm-1"), ["Put the real value in place of <group>."]);
        assert_eq!(said("az containerapp stop -g a -n b"), ["The Azure CLI has no command az containerapp stop."]);
        assert_eq!(said("az nothing-like-this do it").len(), 1);
        assert_eq!(said("X=$(az vm shwo -g a -n b --query id -o tsv)"), ["The Azure CLI has no command az vm shwo. It may be az vm show."]);
    }

    #[test]
    fn only_a_resource_that_must_exist_is_looked_up() {
        let some = |name: &str, group: &str| ((!name.is_empty()).then(|| name.to_string()), (!group.is_empty()).then(|| group.to_string()));
        assert_eq!(target("az vm restart --name vm-1 --resource-group rg-app"), some("vm-1", "rg-app"));
        assert_eq!(target("az webapp config appsettings set -n web-1 -g rg-app --settings A=1"), some("web-1", "rg-app"));
        assert_eq!(target("az vm create -n new -g rg-app"), some("", "rg-app"));
        assert_eq!(target("az group create -n new -l koreacentral"), some("", ""));
        assert_eq!(target("az aks nodepool scale -g rg-app --cluster-name aks-1 -n pool1 -c 3"), some("", "rg-app"));
        assert_eq!(target("az vm restart -n \"$VM\" -g rg-app"), some("", "rg-app"));

        let places: HashMap<String, BTreeSet<String>> = [("vm-1".to_string(), BTreeSet::from(["rg-app".to_string()])), ("group:rg-app".to_string(), BTreeSet::new())].into();
        let compared = |name: &str, group: &str| {
            let mut findings = Vec::new();
            let (name, group) = some(name, group);
            compare(&Target { name, group }, Some(&places), &mut findings);
            findings
        };
        assert!(compared("VM-1", "RG-App").is_empty());
        assert_eq!(compared("vm-2", "rg-app"), [Finding::NoResource("vm-2".into())]);
        assert_eq!(compared("vm-1", "rg-b"), [Finding::OtherGroup { name: "vm-1".into(), groups: vec!["rg-app".into()] }]);
        assert_eq!(compared("", "rg-b"), [Finding::NoGroup("rg-b".into())]);
        let mut findings = Vec::new();
        compare(&Target { name: Some("vm-2".into()), group: None }, None, &mut findings);
        assert!(findings.is_empty(), "without a complete inventory nothing is claimed");
    }
}
