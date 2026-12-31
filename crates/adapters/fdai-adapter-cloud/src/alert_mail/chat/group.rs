// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts of the Azure checks that Core writes in English: one resource, or a list of several that began
//! together. A list becomes a table, so that every item stays readable.

use super::{one_line, short, time_text, MailLang};

/// Items that everybody sees. The rest unfolds, unless it is only one more.
const VISIBLE: usize = 5;
const MAX_ROWS: usize = 100;
const MAX_CELL: usize = 120;

/// The items of one message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Items {
    pub columns: Vec<&'static str>,
    /// The first cell can have a second line with the resource group.
    pub rows: Vec<Vec<String>>,
    /// Items that are only in the Console.
    pub more: usize,
}

impl Items {
    /// `vm-example · rg-example`
    pub fn line(row: &[String]) -> String {
        row.iter().filter(|cell| !cell.is_empty()).map(|cell| cell.replace('\n', " · ")).collect::<Vec<_>>().join(" · ")
    }

    pub fn more_text(&self, lang: MailLang) -> Option<String> {
        (self.more > 0).then(|| match lang {
            MailLang::Ko => format!("외 {}건은 콘솔에서 볼 수 있습니다.", self.more),
            MailLang::En => format!("{} more in the Console.", self.more),
        })
    }

    /// As many items as fit into `max` bytes, when every cell takes `extra` bytes around its text.
    pub fn fit(&self, max: usize, extra: usize) -> Self {
        let mut used = 0;
        let fitting = self.rows.iter().take_while(|row| {
            used += row.iter().map(|cell| cell.len() + extra).sum::<usize>();
            used <= max
        });
        let rows: Vec<_> = fitting.cloned().collect();
        Self { columns: self.columns.clone(), more: self.more + self.rows.len() - rows.len(), rows }
    }

    /// The items that everybody sees, and those that unfold.
    pub fn split(&self) -> (&[Vec<String>], &[Vec<String>]) {
        self.rows.split_at(if self.rows.len() <= VISIBLE + 1 { self.rows.len() } else { VISIBLE })
    }

    pub fn rest_label(&self, lang: MailLang) -> String {
        let rest = self.split().1.len();
        match lang {
            MailLang::Ko => format!("나머지 {rest}건 보기"),
            MailLang::En => format!("Show {rest} more"),
        }
    }
}

pub(super) struct Group {
    pub title: String,
    pub lead: String,
    /// The resource group, when all items share one.
    pub place: Option<(&'static str, String)>,
    pub items: Items,
}

/// Reads a message about several alerts. `None` for every other alert.
pub(super) fn read(kind: &str, title: &str, summary: &str, lang: MailLang) -> Option<Group> {
    if kind == "problems_still_open" {
        return standing(title, summary, lang);
    }
    let mut lines = summary.strip_prefix("Subscription: ")?.lines();
    lines.next()?;
    let (title, count) = title.trim().strip_suffix(')')?.rsplit_once(" (")?;
    let count: usize = count.parse().ok()?;
    let lines: Vec<&str> = lines.map(|line| line.strip_prefix("- ")).collect::<Option<_>>()?;
    let is_rest = |line: &str| line.starts_with("and ") && line.ends_with(" more in the Console");
    let (places, mut cells): (Vec<String>, Vec<Vec<String>>) =
        lines.iter().filter(|line| !is_rest(line)).take(MAX_ROWS).map(|line| cells(kind, &one_line(line), lang)).unzip();
    let first = places.first()?.clone();
    // Items that are only counted may be somewhere else.
    let is_shared = !first.is_empty() && cells.len() == count && places.iter().all(|place| *place == first);
    if !is_shared {
        for (row, place) in cells.iter_mut().zip(&places).filter(|(_, place)| !place.is_empty()) {
            row[0] = format!("{}\n{}", short(&row[0], MAX_CELL), short(place, MAX_CELL));
        }
    }
    let columns = match kind {
        "backup_job_failure" => vec![lang.pick("백업 항목", "Item"), lang.pick("작업", "Job"), lang.pick("시작 시각", "Started")],
        "capacity_running_out" => vec![lang.pick("이름", "Name"), lang.pick("종류", "Kind"), lang.pick("사용량", "In use")],
        "credential_expiring" => vec![lang.pick("이름", "Name"), lang.pick("종류", "Kind"), lang.pick("끝나는 시각", "Ends")],
        "nsg_risky_port" => vec![lang.pick("보안 그룹", "Security group"), lang.pick("규칙", "Rule"), lang.pick("열린 포트", "Open ports")],
        _ => vec![lang.pick("리소스", "Resource")],
    };
    let place_label = if matches!(kind, "backup_job_failure" | "capacity_running_out" | "credential_expiring") { lang.pick("위치", "Place") } else { lang.pick("리소스 그룹", "Resource group") };
    // A column without any value only takes space on a phone.
    let used: Vec<usize> = (0..columns.len()).filter(|at| cells.iter().any(|row| row.get(*at).is_some_and(|cell| !cell.is_empty()))).collect();
    let rows: Vec<Vec<String>> = cells.iter().map(|row| used.iter().map(|at| row.get(*at).map(|cell| if cell.contains('\n') { cell.clone() } else { short(cell, MAX_CELL) }).unwrap_or_default()).collect()).collect();
    let (name, lead) = words(title, lang);
    Some(Group {
        title: match lang {
            MailLang::Ko => format!("{name} {count}건"),
            MailLang::En => format!("{name} ({count})"),
        },
        lead,
        place: is_shared.then_some((place_label, first)),
        items: Items { columns: used.iter().map(|at| columns[*at]).collect(), more: count.saturating_sub(rows.len()), rows },
    })
}

/// The daily summary: a sentence, one line for each problem, and how many alerts are left out. Core writes it
/// in the language of the alert settings.
fn standing(title: &str, summary: &str, lang: MailLang) -> Option<Group> {
    let mut lines = summary.lines();
    let lead = lines.next()?.to_string();
    let (mut rows, mut more) = (Vec::new(), 0);
    for line in lines {
        match line.strip_prefix("- ") {
            Some(row) => {
                let mut cells = row.split('\t').map(|cell| short(cell, MAX_CELL));
                let (what, place, level, since) = (cells.next()?, cells.next()?, cells.next()?, cells.next()?);
                rows.push(vec![if place.is_empty() { what } else { format!("{what}\n{place}") }, level, since]);
            }
            None => more = line.strip_prefix('+')?.parse().ok()?,
        }
    }
    let columns = vec![lang.pick("문제", "Problem"), lang.pick("심각도", "Severity"), lang.pick("처음 발견", "First found")];
    Some(Group { title: title.to_string(), lead, place: None, items: Items { columns, rows, more } })
}

fn words(title: &str, lang: MailLang) -> (String, String) {
    let (ko, en, ko_lead, en_lead) = match title {
        "Azure Resource Health: unplanned outages" => {
            ("리소스 장애", "Resource outages", "Azure가 계획되지 않은 장애로 보고했습니다.", "Azure reports unplanned outages.")
        }
        "Azure Resource Health: degraded resources" => (
            "리소스 성능 저하",
            "Degraded resources",
            "Azure가 성능이 떨어졌다고 보고했습니다. 멈춘 것은 아닙니다.",
            "Azure reports reduced performance. The resources have not stopped.",
        ),
        "Azure Resource Health: unavailable resources" => {
            ("사용할 수 없는 리소스", "Unavailable resources", "Azure가 사용할 수 없는 상태로 보고했습니다.", "Azure reports that these resources are not available.")
        }
        "Resources stopped on request" => {
            ("요청으로 중지된 리소스", "Resources stopped on request", "누군가 요청해서 중지된 리소스입니다.", "Someone asked for these resources to stop.")
        }
        "Backup vaults in a failed state" => {
            ("백업 저장소 오류", "Backup vaults in a failed state", "Azure가 오류 상태로 보고했습니다.", "Azure reports these vaults as failed.")
        }
        "Azure Backup jobs failed" => ("백업 작업 실패", "Failed backup jobs", "마지막 작업이 실패했습니다.", "The last job of each item failed."),
        "Certificates, secrets and keys that end soon or have ended" => (
            "끝나 가거나 이미 끝난 인증서·비밀·키",
            "Certificates, secrets and keys that end soon or have ended",
            "끝나면 이것을 쓰는 서비스의 접속이나 로그인이 막힐 수 있습니다.",
            "When one ends, connections and sign-ins that use it can fail.",
        ),
        "Quotas, addresses and outbound ports that run out" => (
            "거의 다 쓴 할당량·주소·연결 포트",
            "Quotas, addresses and outbound ports that run out",
            "다 쓰면 새 리소스가 만들어지지 않거나, 밖으로 나가는 연결이나 AI 모델 요청이 실패합니다.",
            "When one is used up, new resources, outbound connections or requests to AI models fail.",
        ),
        "Risky ports open to the internet" => (
            "인터넷에 열린 위험 포트",
            "Risky ports open to the internet",
            "모든 인터넷 주소에서 이 포트에 접속할 수 있습니다.",
            "Any internet address can reach these ports.",
        ),
        other => return (other.to_string(), String::new()),
    };
    (lang.pick(ko, en).to_string(), lang.pick(ko_lead, en_lead).to_string())
}

/// The place and the cells of one line. A line in another form stays whole in the first cell.
fn cells(kind: &str, line: &str, lang: MailLang) -> (String, Vec<String>) {
    match kind {
        "backup_job_failure" => line.rsplit_once(", started ").and_then(|(head, at)| {
            let (item, job) = head.rsplit_once(": ")?;
            let (name, place) = name_and_place(item);
            Some((place.to_string(), vec![item_name(name, lang), self::job(job, lang), time_text(at, lang)]))
        }),
        "capacity_running_out" => line.rsplit_once(": ").and_then(|(item, rest)| {
            let (what, measure) = rest.split_once(", ")?;
            let (name, place) = name_and_place(item);
            Some((place.to_string(), vec![name.to_string(), capacity(what, lang).to_string(), in_use(measure, lang)?]))
        }),
        "credential_expiring" => line.rsplit_once(": ").and_then(|(item, rest)| {
            let (what, end) = rest.split_once(", ")?;
            let (name, place) = name_and_place(item);
            let (is_over, at) = match end.strip_prefix("ended ") {
                Some(at) => (true, at),
                None => (false, end.strip_prefix("ends ")?),
            };
            let at = time_text(at, lang);
            let at = if is_over { format!("{at} {}", lang.pick("(끝남)", "(ended)")) } else { at };
            Some((place.to_string(), vec![name.to_string(), credential(what, lang).to_string(), at]))
        }),
        "nsg_risky_port" => line.split_once(": rule ").and_then(|(group, rest)| {
            let (rule, ports) = rest.split_once(", ")?;
            let (name, place) = name_and_place(group);
            Some((place.to_string(), vec![name.to_string(), rule_name(rule, lang), self::ports(ports, lang)]))
        }),
        _ => {
            let (name, place) = name_and_place(line);
            Some((place.to_string(), vec![name.to_string()]))
        }
    }
    .unwrap_or_else(|| (String::new(), vec![line.to_string()]))
}

fn name_and_place(raw: &str) -> (&str, &str) {
    raw.strip_suffix(')').and_then(|rest| rest.rsplit_once(" (")).unwrap_or((raw, ""))
}

fn item_name(raw: &str, lang: MailLang) -> String {
    if raw == "an item without a name" { lang.pick("이름 없는 항목", "Item without a name").to_string() } else { raw.to_string() }
}

fn rule_name(raw: &str, lang: MailLang) -> String {
    if raw == "without a name" { lang.pick("이름 없음", "No name").to_string() } else { raw.to_string() }
}

fn job(raw: &str, lang: MailLang) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "backup" => lang.pick("백업", "Backup").to_string(),
        "restore" => lang.pick("복원", "Restore").to_string(),
        _ => raw.to_string(),
    }
}

fn capacity(raw: &str, lang: MailLang) -> &'static str {
    match raw {
        "subnet" => lang.pick("서브넷 주소", "Subnet addresses"),
        "NAT gateway" => lang.pick("NAT 게이트웨이", "NAT gateway"),
        "load balancer" => lang.pick("부하 분산기의 연결 포트", "Outbound ports of a load balancer"),
        "firewall" => lang.pick("방화벽의 연결 포트", "Outbound ports of a firewall"),
        "App Service" => lang.pick("App Service 앱", "App Service app"),
        "AI model" => lang.pick("AI 모델의 분당 한도", "Limit of an AI model"),
        "AI model of FDAI" => lang.pick("FDAI가 쓰는 AI 모델의 분당 한도", "Limit of the AI model of FDAI"),
        _ => lang.pick("할당량", "Quota"),
    }
}

/// `90 of 100 used (90%)`, `90 of 100 tokens a minute used (90%)`, `92% used`, `120 failed in an hour` or
/// `30 of 100 refused in an hour`
fn in_use(raw: &str, lang: MailLang) -> Option<String> {
    if lang == MailLang::En {
        return Some(raw.to_string());
    }
    if let Some(count) = raw.strip_suffix(" failed in an hour") {
        return Some(format!("한 시간에 {count}번 연결 실패"));
    }
    if let Some((count, all)) = raw.strip_suffix(" refused in an hour").and_then(|rest| rest.split_once(" of ")) {
        return Some(format!("한 시간에 요청 {all}번 중 {count}번 거절"));
    }
    if let Some(percent) = raw.strip_suffix(" used") {
        return Some(format!("{percent} 사용"));
    }
    let (used, rest) = raw.split_once(" of ")?;
    let (limit, percent) = rest.split_once(" used ")?;
    for (unit, word) in [(" tokens a minute", "토큰"), (" requests a minute", "요청")] {
        if let Some(limit) = limit.strip_suffix(unit) {
            return Some(format!("분당 {word} {limit} 중 {used} 사용 {percent}"));
        }
    }
    Some(format!("{limit} 중 {used} 사용 {percent}"))
}

fn credential(raw: &str, lang: MailLang) -> &'static str {
    match raw {
        "certificate" => lang.pick("인증서", "Certificate"),
        "key" => lang.pick("키", "Key"),
        _ => lang.pick("비밀", "Secret"),
    }
}

/// `port 22, 3389` as `22 (SSH), 3389 (RDP)`
fn ports(raw: &str, lang: MailLang) -> String {
    let Some(numbers) = raw.strip_prefix("port ") else { return lang.pick("모든 포트", "Every port").to_string() };
    let named = |port: &str| {
        let service = match port {
            "22" => "SSH",
            "1433" => "SQL Server",
            "3389" => "RDP",
            "5432" => "PostgreSQL",
            "6379" => "Redis",
            _ => return port.to_string(),
        };
        format!("{port} ({service})")
    };
    numbers.split(", ").map(named).collect::<Vec<_>>().join(", ")
}

/// Title and first sentence of an alert about one resource.
pub(super) fn single(kind: &str, title: &str, text: &str, lang: MailLang) -> Option<(String, String)> {
    let of = |ko: &str, en: &str, ko_lead: String, en_lead: String| {
        Some((lang.pick(ko, en).to_string(), if lang == MailLang::Ko { ko_lead } else { en_lead }))
    };
    match kind {
        "resource_health_degraded" => of(
            "리소스 성능이 떨어졌습니다",
            "A resource is degraded",
            String::from("Azure가 성능이 떨어졌다고 보고했습니다. 멈춘 것은 아닙니다."),
            String::from("Azure reports reduced performance. The resource has not stopped."),
        ),
        "backup_vault_failed" => of(
            "백업 저장소가 오류 상태입니다",
            "A backup vault is in a failed state",
            String::from("Azure가 이 백업 저장소를 오류 상태로 보고했습니다."),
            String::from("Azure reports this backup vault as failed."),
        ),
        "backup_job_failure" => {
            let (place, row) = cells(kind, text.strip_prefix("Last failed job of ")?.strip_suffix('.')?, lang);
            let [name, job, at] = row.as_slice() else { return None };
            let place = if place.is_empty() { String::new() } else { format!(" ({place})") };
            of(
                "백업 작업이 실패했습니다",
                "A backup job failed",
                format!("{name}{place}: {at}에 시작한 {job} 작업이 실패했습니다."),
                format!("{name}{place}: the {} job that started at {at} failed.", job.to_lowercase()),
            )
        }
        "capacity_running_out" => {
            let (place, row) = cells(kind, text.strip_suffix('.')?, lang);
            let [name, what, measure] = row.as_slice() else { return None };
            if text.ends_with(" failed in an hour.") {
                return of(
                    "밖으로 나가는 연결이 실패하고 있습니다",
                    "Outbound connections fail",
                    format!("{name} ({place}): {measure}. 연결 포트가 모자랄 때 이렇게 됩니다."),
                    format!("{name} ({place}): {measure}. This happens when outbound ports are used up."),
                );
            }
            let is_own = text.contains(": AI model of FDAI, ");
            if text.ends_with(" refused in an hour.") {
                let (ko, en) = if is_own { ("FDAI의 채팅과 판단이 멈출 수 있습니다.", "The chat and the judgement of FDAI can stop.") } else { ("이 모델을 쓰는 앱이 답을 받지 못합니다.", "Apps that use this model get no answer.") };
                return of(
                    if is_own { "FDAI가 쓰는 AI 모델이 요청을 거절합니다" } else { "AI 모델이 요청을 거절합니다" },
                    if is_own { "The AI model of FDAI refuses requests" } else { "An AI model refuses requests" },
                    format!("{name} ({place}): {measure}. {ko}"),
                    format!("{name} ({place}): {measure}. {en}"),
                );
            }
            of(
                &format!("{what}을 거의 다 썼습니다").replace("소을", "소를").replace("도을", "도를").replace("트을", "트를"),
                &format!("Almost used up: {}", what.to_lowercase()),
                format!("{name} ({place}): {measure}."),
                format!("{name} ({place}): {measure}."),
            )
        }
        "credential_expiring" => {
            let rest = text.strip_prefix("The ")?.strip_suffix('.')?;
            let (what, rest) = rest.split_once(' ')?;
            let (what_ko, what_en) = (credential(what, MailLang::Ko), what);
            if let Some((item, at)) = rest.rsplit_once(" ended at ") {
                let at = time_text(at, lang);
                return of(
                    &format!("{what_ko} 사용 기간이 끝났습니다"),
                    &format!("A {what_en} has ended"),
                    format!("{item}: {at}에 끝났습니다. 이것을 쓰는 접속이나 로그인이 막힐 수 있습니다."),
                    format!("{item} ended at {at}. Connections and sign-ins that use it can fail."),
                );
            }
            let (item, at) = rest.rsplit_once(" ends at ")?;
            let at = time_text(at, lang);
            of(
                &format!("{what_ko} 사용 기간이 곧 끝납니다"),
                &format!("A {what_en} ends soon"),
                format!("{item}: {at}에 끝납니다. 그 뒤에는 이것을 쓰는 접속이나 로그인이 막힐 수 있습니다."),
                format!("{item} ends at {at}. After that, connections and sign-ins that use it can fail."),
            )
        }
        "nsg_risky_port" => {
            let rule = rule_name(title.strip_prefix("Risky port open to the internet: rule ")?, lang);
            let reached = text.split_once(" reach ").and_then(|(_, rest)| rest.split_once(" over ")).map(|(raw, _)| ports(raw, lang))?;
            of(
                "위험한 포트가 인터넷에 열려 있습니다",
                "A risky port is open to the internet",
                format!("규칙 {rule}: 모든 인터넷 주소에서 접속할 수 있습니다. 열린 포트: {reached}"),
                format!("Rule {rule} lets any internet address in. Open ports: {reached}"),
            )
        }
        _ => None,
    }
}

pub(super) fn todo(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "resource_health_outage" | "resource_health_unavailable" => (
            "Azure Portal의 리소스 상태에서 원인과 복구 안내를 확인하세요.",
            "Check the cause and the recovery notice under Resource health in the Azure portal.",
        ),
        "resource_health_degraded" => (
            "Azure Portal의 리소스 상태에서 원인을 확인하고, 이 리소스를 쓰는 업무가 느려졌는지 살펴보세요.",
            "Check the cause under Resource health in the Azure portal, and whether the work that uses the resource got slower.",
        ),
        "backup_job_failure" => (
            "Azure Portal의 백업 작업에서 실패 원인을 확인하고, 고친 뒤 작업을 다시 실행하세요.",
            "Check why it failed under Backup jobs in the Azure portal, fix that, and run the job again.",
        ),
        "backup_vault_failed" => (
            "Azure Portal에서 이 저장소의 상태와 최근 변경, 이 저장소를 쓰는 백업을 확인하세요.",
            "Check the state and the last change of this vault in the Azure portal, and the backups that use it.",
        ),
        "capacity_running_out" => (
            "할당량이면 Azure Portal의 할당량에서 늘려 달라고 요청하세요. 서브넷이면 쓰지 않는 네트워크 연결을 지우거나 새 서브넷을 만드세요. 연결이 실패하면 NAT 게이트웨이에 공용 IP를 더하세요. App Service이면 앱이 연결을 다시 쓰게 고치거나 NAT 게이트웨이를 연결하세요. AI 모델이면 Foundry 포털에서 그 배포의 분당 토큰 한도를 올리세요.",
            "For a quota, ask for more under Quotas in the Azure portal. For a subnet, delete unused network interfaces or add a subnet. For failing connections, add a public IP to a NAT gateway. For App Service, let the app reuse its connections or connect a NAT gateway. For an AI model, raise the tokens per minute of the deployment in the Foundry portal.",
        ),
        "credential_expiring" => (
            "새로 만들어 바꾼 뒤, 이것을 쓰는 앱이 새 것을 읽는지 확인하세요. 자동 갱신을 켜 두었다면 왜 갱신되지 않았는지 확인하세요. 쓰지 않는 것이면 삭제하세요.",
            "Renew it, then check that the apps that use it read the new one. If it renews itself, check why that did not happen. Delete it if nobody uses it.",
        ),
        "nsg_risky_port" => (
            "Azure Portal에서 규칙의 원본을 꼭 필요한 주소로 제한하고, 쓰지 않는 규칙이면 삭제하세요.",
            "In the Azure portal, limit the source of the rule to the addresses that need it. Delete the rule if nobody uses it.",
        ),
        _ => return None,
    })
}
