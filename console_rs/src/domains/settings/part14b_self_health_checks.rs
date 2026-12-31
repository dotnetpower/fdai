// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the health check concludes from its facts. Nothing here reads anything.
//! A fact that could not be read stays "not checked"; it never counts as healthy.

use crate::db_size_history::growth_per_day;
use fdai_http_runtime::health_code::{self, HealthCode};
use serde_json::{json, Value};

#[path = "self_health_backup.rs"]
mod backup;
pub(super) use backup::Backup;

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;
const HOUR: u64 = 3_600;

/// Korean and English.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Text(pub String, pub String);

pub(super) fn text(ko: impl Into<String>, en: impl Into<String>) -> Text {
    Text(ko.into(), en.into())
}

impl Text {
    fn json(&self) -> Value {
        json!({ "ko": self.0, "en": self.1 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Ok,
    Attention,
    Problem,
    Unknown,
}

impl State {
    const fn code(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Attention => "attention",
            Self::Problem => "problem",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Default)]
pub(super) struct Item {
    pub name: Text,
    pub sub: Text,
    pub badge: Option<(Text, &'static str)>,
    /// First and last time, which the screen writes in the time zone of the reader.
    pub seen: Option<(u64, u64)>,
    /// A day that a person entered, without a time.
    pub day: Option<u64>,
}

pub(super) struct Check {
    pub id: &'static str,
    area: char,
    /// A cause of `health_code::CAUSES`. It also decides the state.
    pub cause: Option<&'static str>,
    pub state: State,
    pub reason: Text,
    steps: Vec<Text>,
    facts: Vec<(Text, Value)>,
    items_title: Text,
    pub items: Vec<Item>,
    link: Option<(Text, &'static str)>,
}

impl Check {
    fn new(id: &'static str, area: char, state: State, cause: Option<&'static str>, reason: Text) -> Self {
        Self { id, area, cause, state, reason, steps: Vec::new(), facts: Vec::new(), items_title: Text::default(), items: Vec::new(), link: None }
    }

    fn ok(id: &'static str, area: char, reason: Text) -> Self {
        Self::new(id, area, State::Ok, None, reason)
    }

    fn unknown(id: &'static str, area: char, reason: Text) -> Self {
        Self::new(id, area, State::Unknown, None, reason)
    }

    fn found(id: &'static str, cause: &'static str, reason: Text) -> Self {
        let state = if cause.as_bytes().get(1) == Some(&b'2') { State::Problem } else { State::Attention };
        Self::new(id, cause.chars().next().unwrap_or('?'), state, Some(cause), reason)
    }

    fn step(mut self, ko: &str, en: &str) -> Self {
        self.steps.push(text(ko, en));
        self
    }

    fn fact(mut self, ko: &str, en: &str, value: impl Into<Value>) -> Self {
        self.facts.push((text(ko, en), value.into()));
        self
    }

    fn list(mut self, ko: &str, en: &str, items: Vec<Item>) -> Self {
        self.items_title = text(ko, en);
        self.items = items;
        self
    }

    fn link(mut self, ko: &str, en: &str, href: &'static str) -> Self {
        self.link = Some((text(ko, en), href));
        self
    }

    fn json(&self) -> Value {
        let name = health_code::AREAS.iter().find(|a| a.0 == self.area).map_or_else(Text::default, |a| text(a.1, a.2));
        json!({
            "id": self.id,
            "name": name.json(),
            "state": self.state.code(),
            "code": self.cause,
            "reason": self.reason.json(),
            "steps": self.steps.iter().map(Text::json).collect::<Vec<_>>(),
            "facts": self.facts.iter().map(|(label, value)| json!([label.json(), value])).collect::<Vec<_>>(),
            "items_title": self.items_title.json(),
            "items": self.items.iter().map(|i| json!({
                "name": i.name.json(),
                "sub": i.sub.json(),
                "badge": i.badge.as_ref().map(|(words, tone)| json!({ "text": words.json(), "tone": tone })),
                "seen": i.seen,
                "day": i.day,
            })).collect::<Vec<_>>(),
            "links": self.link.iter().map(|(label, href)| json!({ "label": label.json(), "href": href })).collect::<Vec<_>>(),
        })
    }
}

/* ---------- Facts ---------- */

pub(super) struct Service {
    pub id: String,
    pub name: Text,
    /// This installation has an address for it, or it answered.
    pub expected: bool,
    pub answers: bool,
    pub latency_ms: Option<u64>,
    /// Starts in the last hour.
    pub starts: u64,
}

#[derive(Default)]
pub(super) struct Database {
    pub answer_ms: u64,
    pub size: u64,
    pub connections: u64,
    pub max_connections: u64,
    pub read_only: bool,
    pub longest_query_secs: u64,
    pub waiting_for_lock: u64,
    pub tables: Vec<(String, u64)>,
    pub sizes: Vec<(u64, u64)>,
}

pub(super) struct Scope {
    pub name: String,
    pub read_at: Option<u64>,
}

pub(super) struct Job {
    pub id: String,
    pub interval: u64,
    pub last_run: Option<u64>,
    pub failed: bool,
}

pub(super) struct Channel {
    pub kind: String,
    pub stopped: bool,
    pub since: Option<u64>,
    pub reason: String,
}

#[derive(Default)]
pub(super) struct Alerts {
    pub channels: Vec<Channel>,
    /// In the last day.
    pub sent: u64,
    pub failed: u64,
}

#[derive(Default)]
pub(super) struct Monitoring {
    pub total: u64,
    pub without_data: u64,
    /// Title and number of items.
    pub causes: Vec<(Text, u64)>,
}

#[derive(Default)]
pub(super) struct AiUse {
    pub configured: bool,
    pub last_use: Option<u64>,
    pub calls: u64,
    pub failures: u64,
}

#[derive(Default)]
pub(super) struct Migrations {
    /// The installer writes the record. A database that was made in another way has none.
    pub no_record: bool,
    pub expected: u64,
    pub missing: Vec<String>,
}

#[derive(Default)]
pub(super) struct Work {
    pub waiting: u64,
    pub set_aside: u64,
}

#[derive(Default)]
pub(super) struct ErrorKind {
    pub service: Text,
    pub title: Text,
    pub times: u64,
    pub crash: bool,
    /// How many of them came within minutes of a start or stop of a service.
    pub around_restart: u64,
    pub first: u64,
    pub last: u64,
    /// In how many different hours it came.
    pub hours: u64,
    /// The last start of the service.
    pub started: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Course {
    Ongoing,
    Over,
    OnlyAroundRestart,
}

impl ErrorKind {
    pub(super) fn course(&self, now: u64) -> Course {
        let ago = now.saturating_sub(self.last);
        let quiet_since_start = self.started > self.last && now.saturating_sub(self.started) >= 600;
        if self.around_restart >= self.times {
            Course::OnlyAroundRestart
        } else if !quiet_since_start && (ago <= HOUR || (self.hours >= 3 && ago <= 6 * HOUR)) {
            Course::Ongoing
        } else {
            Course::Over
        }
    }
}

/// `None` is a fact that could not be read.
#[derive(Default)]
pub(super) struct Facts {
    pub now: u64,
    pub version: String,
    pub services: Vec<Service>,
    pub database: Option<Database>,
    pub scopes: Option<Vec<Scope>>,
    pub scope_interval: u64,
    pub jobs: Option<Vec<Job>>,
    /// Names of the areas that cannot be read, and whether the resources are one of them.
    pub permissions: Option<(Vec<Text>, bool)>,
    pub monitoring: Option<Monitoring>,
    pub ai: Option<AiUse>,
    pub alerts: Option<Alerts>,
    /// Name, address and effect of each blocked path, and how many were tested.
    pub outside: Option<(Vec<(Text, String, Text)>, usize)>,
    pub migrations: Option<Migrations>,
    pub work: Option<Work>,
    pub errors: Option<Vec<ErrorKind>>,
    pub backup: Option<Backup>,
}

/* ---------- Words ---------- */

pub(super) fn bytes(value: u64) -> String {
    let (unit, name) = if value >= GB { (GB, "GB") } else { (MB, "MB") };
    let tenths = u128::from(value) * 10 / u128::from(unit);
    if unit == GB || tenths < 100 {
        format!("{}.{} {name}", tenths / 10, tenths % 10)
    } else {
        format!("{} {name}", tenths / 10)
    }
}

fn span(seconds: u64) -> Text {
    let (n, ko, en) = match seconds {
        0..=119 => (seconds, "초", "second"),
        120..=7_199 => (seconds / 60, "분", "minute"),
        7_200..=172_799 => (seconds / 3_600, "시간", "hour"),
        _ => (seconds / 86_400, "일", "day"),
    };
    text(format!("{n}{ko}"), format!("{n} {en}{}", if n == 1 { "" } else { "s" }))
}

fn since(now: u64, at: u64) -> Text {
    if now.saturating_sub(at) < 5 {
        return text("방금", "just now");
    }
    let Text(ko, en) = span(now.saturating_sub(at));
    text(format!("{ko} 전"), format!("{en} ago"))
}

fn at(secs: u64) -> Value {
    json!({ "at": secs })
}

fn no_database(id: &'static str, area: char) -> Check {
    Check::unknown(id, area, text("데이터베이스에서 읽지 못해 확인하지 못했습니다", "Not checked, because the database could not be read"))
}

const fn verb(n: usize) -> &'static str {
    if n == 1 { "is" } else { "are" }
}

/* ---------- Checks ---------- */

fn services(facts: &Facts) -> Check {
    const ID: &str = "services";
    let item = |s: &Service, sub: Text| Item { name: s.name.clone(), sub, ..Item::default() };
    let expected: Vec<&Service> = facts.services.iter().filter(|s| s.expected).collect();
    let silent: Vec<&Service> = expected.iter().copied().filter(|s| !s.answers).collect();
    if !silent.is_empty() {
        let core = silent.iter().any(|s| s.id == "fdai-core-control-plane");
        let names = |pick: fn(&Text) -> &str| silent.iter().map(|s| pick(&s.name)).collect::<Vec<_>>().join(", ");
        return Check::found(ID, if core { "S21" } else { "S22" }, text(
            format!("응답하지 않는 서비스: {}", names(|t| &t.0)),
            format!("No answer from: {}", names(|t| &t.1)),
        ))
        .list("응답하지 않는 서비스", "Services without an answer", silent.iter().map(|s| item(s, Text::default())).collect())
        .step("Azure에서 이 서비스의 컨테이너가 실행 중인지 확인하고, 멈췄으면 다시 시작하세요.", "Check in Azure that the container of this service runs, and restart it when it stopped.")
        .step("다시 시작해도 응답하지 않으면 진단 파일을 전달하세요.", "Hand over the diagnostic file when it still does not answer.")
        .link("서비스 상태 보기", "Open the services", "/settings/diagnostics?view=status");
    }
    let restarting: Vec<&Service> = facts.services.iter().filter(|s| s.starts >= 3).collect();
    if let Some(worst) = restarting.iter().max_by_key(|s| s.starts) {
        return Check::found(ID, "S11", text(
            format!("{} 서비스가 한 시간 동안 {}번 시작했습니다", worst.name.0, worst.starts),
            format!("{} started {} times within an hour", worst.name.1, worst.starts),
        ))
        .list("자주 시작한 서비스", "Services that started often", restarting.iter().map(|s| item(s, text(format!("{}번", s.starts), format!("{} times", s.starts)))).collect())
        .step("업데이트나 설정 변경을 하지 않았다면 메모리 부족이나 오류로 다시 시작한 것입니다. 진단 파일을 전달하세요.", "Without an update or a changed setting, it restarted because of an error or too little memory. Hand over the diagnostic file.")
        .link("동작 로그 보기", "Open the operation log", "/settings/diagnostics?view=log");
    }
    let slow: Vec<&Service> = expected.iter().copied().filter(|s| s.latency_ms.is_some_and(|ms| ms > 2_000)).collect();
    if let Some(worst) = slow.iter().max_by_key(|s| s.latency_ms) {
        let ms = worst.latency_ms.unwrap_or(0);
        return Check::found(ID, "S12", text(
            format!("{} 서비스가 답하는 데 {}초 걸렸습니다", worst.name.0, ms / 1_000),
            format!("{} took {} seconds to answer", worst.name.1, ms / 1_000),
        ))
        .step("몇 분 뒤 다시 점검하세요. 계속 느리면 컨테이너의 CPU와 메모리를 확인하세요.", "Check again in some minutes. When it stays slow, look at the CPU and memory of the container.")
        .link("서비스 상태 보기", "Open the services", "/settings/diagnostics?view=status");
    }
    Check::ok(ID, 'S', text(format!("필요한 서비스 {}개가 모두 응답합니다", expected.len()), format!("Every needed service answers ({})", expected.len())))
}

/// What the tables that grow large hold. The diagnostic file keeps their real names for support.
const TABLE_WORDS: &[(&str, &str, &str)] = &[
    ("agent_event", "에이전트 이벤트", "Agent events"),
    ("agent_event_delivery", "에이전트 이벤트 전달 기록", "Deliveries of agent events"),
    ("audit_log", "감사 기록", "Audit records"),
    ("azure_telemetry_rollup_hourly", "시간별 지표 요약", "Hourly metric summaries"),
    ("azure_telemetry_series", "Azure 지표", "Azure metrics"),
    ("conversation_record", "AI 채팅 대화", "AI chat conversations"),
    ("conversation_turn", "AI 채팅 질문과 답변", "AI chat questions and answers"),
    ("inventory_observation_journal", "리소스 관측 기록", "Resource observation records"),
    ("inventory_snapshot_resource", "리소스 목록 사본", "Copies of the resource list"),
    ("llm_invocation", "AI 모델 호출 기록", "AI model calls"),
    ("ontology_link", "리소스 연결", "Resource links"),
    ("ontology_link_version", "리소스 연결의 변경 이력", "History of resource links"),
    ("ontology_resource", "리소스 정보", "Resource details"),
    ("ontology_resource_version", "리소스 정보의 변경 이력", "History of resource details"),
    ("operational_state_transition", "상태 변화 기록", "State changes"),
    ("state_kv", "설정과 저장된 상태", "Settings and saved state"),
];

fn table_words(table: &str) -> Text {
    TABLE_WORDS.iter().find(|(name, ..)| *name == table).map_or_else(
        || text(format!("그 밖의 자료 ({table})"), format!("Other data ({table})")),
        |(_, ko, en)| text(*ko, *en),
    )
}

fn database(facts: &Facts) -> Check {
    const ID: &str = "database";
    let Some(db) = &facts.database else {
        return Check::found(ID, "D21", text("데이터베이스에 연결하지 못했습니다", "The database cannot be reached"))
            .step("Azure에서 PostgreSQL 서버가 실행 중인지 확인하세요.", "Check in Azure that the PostgreSQL server runs.")
            .step("서버가 실행 중이면 저장 공간, 방화벽, 비공개 연결을 확인하세요.", "When it runs, look at its storage, its firewall and the private connection.");
    };
    let growth = growth_per_day(&db.sizes);
    let used_percent = db.connections * 100 / db.max_connections.max(1);
    let grows_fast = growth.filter(|day| *day > GB || (*day > 200 * MB && *day * 20 > db.size));
    let check = if db.read_only {
        Check::found(ID, "D23", text("데이터베이스가 읽기 전용이라 새 자료를 저장하지 못합니다", "The database is read-only, so nothing new is stored"))
            .step("Azure PostgreSQL은 저장 공간이 거의 차면 읽기 전용이 됩니다. Azure에서 저장 공간을 늘리세요.", "Azure PostgreSQL becomes read-only when its storage is almost full. Increase the storage in Azure.")
    } else if used_percent >= 90 {
        Check::found(ID, "D22", text(format!("연결 {}개 중 {}개를 쓰고 있습니다", db.max_connections, db.connections), format!("{} of {} connections are in use", db.connections, db.max_connections)))
            .step("Azure에서 PostgreSQL의 크기를 한 단계 올리면 연결 수가 늘어납니다.", "The next larger PostgreSQL size in Azure allows more connections.")
    } else if db.waiting_for_lock > 0 || db.longest_query_secs > 300 {
        let Text(ko, en) = span(db.longest_query_secs);
        let reason = if db.longest_query_secs > 300 {
            text(format!("{ko} 동안 끝나지 않은 조회가 있습니다"), format!("A query has been running for {en}"))
        } else {
            text(format!("잠금이 풀리기를 기다리는 조회가 {}개 있습니다", db.waiting_for_lock), format!("Queries that wait for a lock: {}", db.waiting_for_lock))
        };
        Check::found(ID, "D14", reason).step("10분 뒤 다시 점검하세요. 그대로면 진단 파일을 전달하세요.", "Check again in 10 minutes. Hand over the diagnostic file when it is still there.")
    } else if let Some(day) = grows_fast {
        Check::found(ID, "D13", text(format!("하루에 {}씩 커지고 있습니다", bytes(day)), format!("It grows by {} a day", bytes(day))))
            .step("Azure에서 데이터베이스 저장 공간의 여유를 확인하세요. 다 차면 새 자료를 저장하지 못합니다.", "Check in Azure how much storage of the database is left. Nothing new is stored once it is full.")
    } else if used_percent >= 75 {
        Check::found(ID, "D12", text(format!("연결 {}개 중 {}개를 쓰고 있습니다", db.max_connections, db.connections), format!("{} of {} connections are in use", db.connections, db.max_connections)))
            .step("계속 이 수준이면 Azure에서 PostgreSQL의 크기를 한 단계 올리세요.", "When it stays like this, choose the next larger PostgreSQL size in Azure.")
    } else if db.answer_ms > 1_000 {
        Check::found(ID, "D11", text(format!("간단한 조회의 답이 {} ms 걸렸습니다", db.answer_ms), format!("A simple query took {} ms", db.answer_ms)))
            .step("Azure에서 PostgreSQL의 CPU와 디스크 사용량을 확인하세요.", "Look at the CPU and the disk of PostgreSQL in Azure.")
    } else {
        Check::ok(ID, 'D', text(format!("{}, {} ms 안에 답합니다", bytes(db.size), db.answer_ms.max(1)), format!("{}, answers within {} ms", bytes(db.size), db.answer_ms.max(1))))
    };
    let not_yet = json!({ "ko": "여섯 시간 넘게 재면 나옵니다", "en": "Known after six hours of measuring" });
    let tables = db.tables.iter().map(|(name, size)| Item { name: table_words(name), sub: text(bytes(*size), bytes(*size)), ..Item::default() }).collect();
    check
        .fact("크기", "Size", bytes(db.size))
        .fact("하루 증가량", "Growth a day", growth.map_or(not_yet, |day| json!(bytes(day))))
        .fact("연결", "Connections", format!("{} / {}", db.connections, db.max_connections))
        .fact("응답 시간", "Response time", format!("{} ms", db.answer_ms))
        .fact("남은 저장 공간", "Storage left", json!({ "ko": "Azure에서만 확인할 수 있습니다", "en": "Only Azure knows it" }))
        .list("저장 공간을 많이 쓰는 자료", "Data that takes the most storage", tables)
}

fn collection(facts: &Facts) -> Check {
    const ID: &str = "collection";
    let Some(scopes) = &facts.scopes else { return no_database(ID, 'C') };
    if scopes.is_empty() {
        return Check::unknown(ID, 'C', text("관제할 구독을 아직 고르지 않았습니다", "No subscription is chosen yet")).link("관제 범위 보기", "Open the monitoring scope", "/settings/scope");
    }
    let late_after = (facts.scope_interval * 5).max(900);
    let mut late: Vec<(&Scope, u64)> = scopes
        .iter()
        .filter_map(|s| Some((s, facts.now.saturating_sub(s.read_at?))))
        .filter(|(_, age)| *age > late_after)
        .collect();
    late.sort_by_key(|(_, age)| std::cmp::Reverse(*age));
    let never: Vec<&Scope> = scopes.iter().filter(|s| s.read_at.is_none()).collect();
    let mut items: Vec<Item> = never.iter().map(|s| Item { name: text(&s.name, &s.name), sub: text("아직 읽은 적이 없습니다", "Not read yet"), ..Item::default() }).collect();
    items.extend(late.iter().map(|(s, age)| {
        let Text(ko, en) = span(*age);
        Item { name: text(&s.name, &s.name), sub: text(format!("마지막으로 읽은 때 {ko} 전"), format!("Last read {en} ago")), ..Item::default() }
    }));
    let waiting = items.len();
    let check = if waiting == scopes.len() {
        Check::found(ID, "C21", text(format!("구독 {}개를 모두 읽지 못하고 있습니다", scopes.len()), format!("None of the {} subscriptions is read", scopes.len())))
            .step("핵심 제어 서비스가 응답하는지 먼저 확인하세요.", "First check that the core control service answers.")
            .step("응답한다면 FDAI 관리 ID에 구독의 읽기 권한이 있는지 확인하세요.", "When it does, check that the managed identity of FDAI may read the subscriptions.")
    } else if let Some((_, age)) = late.first() {
        let Text(ko, en) = span(*age);
        Check::found(ID, "C11", text(
            format!("구독 {}개 중 {waiting}개가 늦습니다. 가장 오래된 것은 {ko} 전 자료입니다", scopes.len()),
            format!("{waiting} of {} subscriptions {} late. The oldest data is {en} old", scopes.len(), verb(waiting)),
        ))
        .step("이 구독에 FDAI 관리 ID의 읽기 권한이 남아 있는지 확인하세요.", "Check that the managed identity of FDAI still may read these subscriptions.")
    } else if !never.is_empty() {
        Check::found(ID, "C12", text(format!("구독 {}개 중 {}개를 아직 읽지 않았습니다", scopes.len(), never.len()), format!("{} of {} subscriptions {} not read yet", never.len(), scopes.len(), verb(never.len()))))
            .step("방금 더한 구독이면 몇 분 기다리세요. 그대로면 읽기 권한을 확인하세요.", "Wait some minutes for a subscription that was just added. After that, check the read access.")
    } else {
        let oldest = scopes.iter().filter_map(|s| s.read_at).min().unwrap_or(facts.now);
        let Text(ko, en) = since(facts.now, oldest);
        return Check::ok(ID, 'C', text(format!("구독 {}개를 모두 읽고 있습니다. 가장 오래된 것도 {ko} 자료입니다", scopes.len()), format!("Every subscription is read ({}). The oldest data is from {en}", scopes.len())));
    };
    check.list("늦은 구독", "Late subscriptions", items).link("관제 범위 보기", "Open the monitoring scope", "/settings/scope")
}

const JOB_NAMES: &[(&str, &str, &str)] = &[
    ("inventory", "Azure 자원 목록", "Azure resource list"),
    ("activity-log", "활동 로그", "Activity log"),
    ("metrics", "지표", "Metrics"),
    ("logs", "로그", "Logs"),
    ("rules", "규칙 점검", "Rule checks"),
    ("resource-health", "자원 상태", "Resource health"),
    ("service-health", "Azure 서비스 상태", "Azure service health"),
    ("network-config", "네트워크 구성", "Network configuration"),
    ("guest-logs", "서버 안의 로그", "Logs inside servers"),
    ("recovery", "복구 준비", "Recovery"),
    ("cost", "비용", "Cost"),
    ("ai-agents", "AI 에이전트 기록", "AI agent telemetry"),
    ("pg-direct-access", "데이터베이스 직접 접속", "Direct database access"),
    ("defender-cves", "Defender 취약점", "Defender vulnerabilities"),
    ("package-vulnerabilities", "패키지와 이미지 취약점 목록", "Package and image vulnerabilities"),
    ("threat-feeds", "위협 정보", "Threat feeds"),
    ("entra-logs", "로그인 기록", "Sign-in logs"),
    ("recovery-points", "복구 지점", "Restore points"),
    ("readiness", "시작 점검", "Startup check"),
    ("cve-feed-sync", "취약점(CVE) 목록 동기화", "Vulnerability list synchronisation"),
    ("catalog", "규칙 목록", "Rule catalog"),
];

fn jobs(facts: &Facts) -> Check {
    const ID: &str = "jobs";
    let Some(jobs) = &facts.jobs else { return no_database(ID, 'J') };
    if jobs.is_empty() {
        return Check::unknown(ID, 'J', text("실행된 정기 작업이 아직 없습니다", "No regular job ran yet"));
    }
    let bad: Vec<Item> = jobs
        .iter()
        .filter_map(|job| {
            let age = facts.now.saturating_sub(job.last_run?);
            let late = job.interval > 0 && age > (job.interval * 3).max(job.interval + 600);
            let name = JOB_NAMES.iter().find(|n| n.0 == job.id).map_or_else(|| text(&job.id, &job.id), |n| text(n.1, n.2));
            let Text(ko, en) = since(facts.now, job.last_run?);
            match (late, job.failed) {
                (true, _) => Some(Item { name, sub: text(format!("마지막 실행 {ko}"), format!("Last run {en}")), ..Item::default() }),
                (false, true) => Some(Item { name, sub: text(format!("{ko} 실행이 실패했습니다"), format!("The run {en} failed")), ..Item::default() }),
                _ => None,
            }
        })
        .collect();
    if bad.is_empty() {
        return Check::ok(ID, 'J', text(format!("{}개가 제때 실행되고 있습니다", jobs.len()), format!("Every job runs on time ({})", jobs.len())));
    }
    let most = bad.len() * 2 > jobs.len();
    Check::found(ID, if most { "J21" } else { "J11" }, text(
        format!("{}개 중 {}개가 늦거나 실패했습니다", jobs.len(), bad.len()),
        format!("{} of {} {} late or failed", bad.len(), jobs.len(), verb(bad.len())),
    ))
    .list("늦거나 실패한 작업", "Late or failed jobs", bad)
    .step("핵심 제어 서비스가 응답하는지 확인하세요. 응답하는데도 늦으면 진단 파일을 전달하세요.", "Check that the core control service answers. When it does, hand over the diagnostic file.")
    .link("정기 작업 보기", "Open the regular jobs", "/operations/scheduler-runs")
}

fn permissions(facts: &Facts) -> Check {
    const ID: &str = "permissions";
    let Some((missing, resources)) = &facts.permissions else { return no_database(ID, 'P') };
    if missing.is_empty() && facts.scopes.as_ref().is_some_and(Vec::is_empty) {
        return Check::unknown(ID, 'P', text("구독을 고른 뒤에 확인할 수 있습니다", "Known once a subscription is chosen"));
    }
    if missing.is_empty() {
        return Check::ok(ID, 'P', text("권한이 없어 읽지 못한 자료가 없습니다", "Nothing is unread because of a missing permission"));
    }
    let names = |pick: fn(&Text) -> &str| missing.iter().map(pick).collect::<Vec<_>>().join(", ");
    Check::found(ID, if *resources { "P21" } else { "P11" }, text(
        format!("읽지 못하는 자료: {}", names(|t| &t.0)),
        format!("Cannot be read: {}", names(|t| &t.1)),
    ))
    .list("읽지 못하는 자료", "Cannot be read", missing.iter().map(|name| Item { name: name.clone(), sub: Text::default(), ..Item::default() }).collect())
    .step("관제 범위 화면의 수집 준비에서 필요한 역할과 명령을 확인하세요.", "The monitoring scope screen shows the role and the command for each one.")
    .link("관제 범위 보기", "Open the monitoring scope", "/settings/scope")
}

fn monitoring(facts: &Facts) -> Check {
    const ID: &str = "monitoring";
    let Some(m) = &facts.monitoring else {
        return Check::unknown(ID, 'M', text("핵심 제어 서비스에서 결과를 받지 못했습니다", "The core control service gave no result"));
    };
    if m.without_data == 0 {
        return Check::ok(ID, 'M', text(format!("{}개 항목 모두 자료가 들어오고 있습니다", m.total), format!("Data arrives for every item ({})", m.total)));
    }
    let items = m.causes.iter().map(|(name, n)| Item { name: name.clone(), sub: text(format!("항목 {n}개"), if *n == 1 { "1 item".into() } else { format!("{n} items") }), ..Item::default() }).collect();
    Check::found(ID, if m.without_data * 2 > m.total { "M12" } else { "M11" }, text(
        format!("{}개 항목 중 {}개에 판단할 자료가 없습니다", m.total, m.without_data),
        format!("{} of {} items have no data to judge", m.without_data, m.total),
    ))
    .list("원인", "Causes", items)
    .step("원인마다 필요한 설정이 다릅니다. 필수 관제 화면에서 원인별로 할 일을 확인하세요.", "Each cause needs its own setting. The mandatory monitoring screen shows what to do.")
    .link("필수 관제 보기", "Open mandatory monitoring", "/governance/rules?tab=watch")
}

fn ai(facts: &Facts) -> Check {
    const ID: &str = "ai";
    let Some(ai) = &facts.ai else { return no_database(ID, 'A') };
    if !ai.configured && ai.last_use.is_none() {
        return Check::ok(ID, 'A', text("AI 모델을 연결하지 않았습니다", "No AI model is connected"));
    }
    if ai.failures > 0 {
        return Check::found(ID, "A11", text(format!("최근 하루에 AI 호출 오류가 {}번 있었습니다", ai.failures), format!("AI calls failed {} times in the last day", ai.failures)))
            .fact("최근 하루 성공한 호출", "Successful calls in the last day", ai.calls.to_string())
            .step("설정의 AI 모델 화면에서 연결 시험을 하세요.", "Test the connection on the AI models screen of the settings.")
            .link("AI 모델 보기", "Open the AI models", "/settings/models");
    }
    match ai.last_use {
        Some(last) => {
            let Text(ko, en) = since(facts.now, last);
            Check::ok(ID, 'A', text(format!("마지막 사용 {ko}, 최근 하루 오류 없음"), format!("Last used {en}, no error in the last day")))
        }
        None => Check::unknown(ID, 'A', text("아직 한 번도 쓰지 않아 상태를 모릅니다", "Never used yet, so its state is not known")).link("AI 모델 보기", "Open the AI models", "/settings/models"),
    }
}

fn channel_name(kind: &str) -> Text {
    match kind {
        "teams" => text("Teams", "Teams"),
        "slack" => text("Slack", "Slack"),
        "telegram" => text("Telegram", "Telegram"),
        "email" | "mail" => text("메일", "Mail"),
        "webhook" => text("웹훅", "Webhook"),
        other => text(other, other),
    }
}

/// What the other side answered, in words when its code is known.
fn channel_answer(raw: &str) -> Value {
    if raw.contains("WorkflowTriggerIsNotEnabled") {
        return text(format!("받는 쪽 워크플로가 꺼져 있습니다 ({raw})"), format!("The receiving workflow is switched off ({raw})")).json();
    }
    json!(raw)
}

fn alerts(facts: &Facts) -> Check {
    const ID: &str = "alerts";
    let Some(a) = &facts.alerts else { return no_database(ID, 'N') };
    let stopped: Vec<&Channel> = a.channels.iter().filter(|c| c.stopped).collect();
    if let Some(first) = stopped.first() {
        let names = |pick: fn(&Text) -> &str| stopped.iter().map(|c| pick(&channel_name(&c.kind)).to_string()).collect::<Vec<_>>().join(", ");
        let mut check = Check::found(ID, "N21", text(
            format!("{} 채널이 멈춰 알림이 나가지 않습니다", names(|t| &t.0)),
            format!("Alerts are not sent, because this channel stopped: {}", names(|t| &t.1)),
        ))
        .step("받는 쪽의 설정이 켜져 있는지 확인한 뒤, 연동 화면에서 시험 알림을 보내세요.", "Check that the receiving side is switched on, then send a test alert from the integrations screen.")
        .link("연동 보기", "Open the integrations", "/settings/integrations")
        .fact("상대의 답", "Their answer", channel_answer(&first.reason));
        if let Some(since) = first.since {
            check = check.fact("멈춘 때", "Stopped at", at(since));
        }
        return check;
    }
    if a.failed > 0 {
        return Check::found(ID, "N11", text(format!("최근 하루에 알림 {}건을 보내지 못했습니다", a.failed), format!("{} alerts were not sent in the last day", a.failed)))
            .fact("보낸 알림", "Alerts sent", a.sent.to_string())
            .step("연동 화면에서 시험 알림을 보내 보세요.", "Send a test alert from the integrations screen.")
            .link("연동 보기", "Open the integrations", "/settings/integrations");
    }
    if a.channels.is_empty() && a.sent == 0 {
        return Check::ok(ID, 'N', text("최근 하루에 보낼 알림이 없었습니다", "There was no alert to send in the last day"));
    }
    Check::ok(ID, 'N', text(format!("최근 하루에 실패한 알림이 없습니다 (보냄 {}건)", a.sent), format!("No alert failed in the last day ({} sent)", a.sent)))
}

fn outside(facts: &Facts) -> Check {
    const ID: &str = "outside";
    let Some((blocked, tested)) = &facts.outside else {
        return Check::unknown(ID, 'X', text("최근에 확인한 주소가 없습니다", "No address was checked lately"));
    };
    if blocked.is_empty() {
        return Check::ok(ID, 'X', text(format!("주소 {tested}곳에 모두 연결됩니다"), format!("Every address can be reached ({tested})")));
    }
    let items = blocked.iter().map(|(name, host, effect)| Item { name: name.clone(), sub: text(format!("{host} · {}", effect.0), format!("{host} · {}", effect.1)), ..Item::default() }).collect();
    Check::found(ID, "X11", text(format!("주소 {tested}곳 중 {}곳이 막혔습니다", blocked.len()), format!("{} of {tested} addresses {} blocked", blocked.len(), verb(blocked.len()))))
        .list("막힌 주소", "Blocked addresses", items)
        .step("네트워크 담당자에게 외부 연결 탭의 요청문을 보내세요.", "Send the request text of the outside connections tab to the network team.")
        .link("외부 연결 보기", "Open the outside connections", "/settings/diagnostics?view=outbound")
}

fn version(facts: &Facts) -> Check {
    const ID: &str = "version";
    let shown = if facts.version.is_empty() { text("버전 기록 없음", "Version not recorded") } else { text(&facts.version, &facts.version) };
    match &facts.migrations {
        None => Check::unknown(ID, 'V', text(format!("{}, 데이터베이스 변경 기록을 읽지 못했습니다", shown.0), format!("{}, the record of database changes could not be read", shown.1))),
        Some(m) if m.no_record => Check::unknown(ID, 'V', text(
            format!("{}, 설치 프로그램으로 만든 데이터베이스가 아니어서 변경 기록이 없습니다", shown.0),
            format!("{}, the database was not made by the installer, so there is no record of its changes", shown.1),
        ))
        .step("개발용 컴퓨터에서는 정상이며 할 일이 없습니다.", "This is normal on a computer for development. Nothing needs to be done.")
        .step("Azure에 설치한 FDAI라면 업데이트를 한 번 실행하세요. 그때 기록이 만들어집니다.", "For FDAI in Azure, run an update once. It makes the record."),
        Some(m) if m.missing.is_empty() => Check::ok(ID, 'V', text(format!("{}, 데이터베이스 변경 {}개가 모두 적용됐습니다", shown.0, m.expected), format!("{}, every database change is applied ({})", shown.1, m.expected))),
        Some(m) => Check::found(ID, "V11", text(
            format!("{}, 데이터베이스 변경 {}개가 적용되지 않았습니다", shown.0, m.missing.len()),
            format!("{}, {} database changes are not applied", shown.1, m.missing.len()),
        ))
        .list("적용되지 않은 변경", "Changes that are not applied", m.missing.iter().map(|name| Item { name: text(name, name), sub: Text::default(), ..Item::default() }).collect())
        .step("같은 버전으로 업데이트를 한 번 더 실행하면 남은 변경만 적용됩니다.", "Run the update to the same version once more. It applies only what is left."),
    }
}

fn work(facts: &Facts) -> Check {
    const ID: &str = "events";
    let Some(w) = &facts.work else { return no_database(ID, 'E') };
    if w.waiting >= 100 {
        return Check::found(ID, "E11", text(format!("10분 넘게 기다리는 일이 {}건 있습니다", w.waiting), format!("{} pieces of work wait for more than 10 minutes", w.waiting)))
            .step("핵심 제어 서비스가 응답하는지 확인하세요. 줄지 않으면 진단 파일을 전달하세요.", "Check that the core control service answers. Hand over the diagnostic file when the number does not fall.");
    }
    if w.set_aside > 0 {
        return Check::found(ID, "E12", text(format!("여러 번 실패해 제외한 일이 {}건 있습니다", w.set_aside), format!("{} pieces of work were set aside after several failures", w.set_aside)))
            .step("진단 파일을 전달하면 원인을 확인할 수 있습니다.", "The diagnostic file shows the cause.");
    }
    Check::ok(ID, 'E', text("밀린 일이 없습니다", "Nothing is waiting"))
}

fn errors(facts: &Facts) -> Check {
    const ID: &str = "errors";
    let Some(kinds) = &facts.errors else {
        return Check::unknown(ID, 'R', text("동작 로그를 읽지 못했습니다", "The operation log could not be read"));
    };
    if kinds.is_empty() {
        return Check::ok(ID, 'R', text("최근 하루 오류가 없습니다", "No error in the last day"));
    }
    let of = |course: Course| kinds.iter().filter(move |k| k.course(facts.now) == course);
    let ongoing = of(Course::Ongoing).count();
    let crashes: u64 = kinds.iter().filter(|k| k.crash).map(|k| k.times).sum();
    let items = [Course::Ongoing, Course::Over, Course::OnlyAroundRestart].into_iter().flat_map(|course| {
        let badge = match course {
            Course::Ongoing => (text("계속 남", "Still coming"), "sre"),
            Course::Over => (text("멈춤", "Stopped"), "neutral"),
            Course::OnlyAroundRestart => (text("재시작 때만", "Only at a restart"), "neutral"),
        };
        of(course).map(move |k| Item {
            name: k.title.clone(),
            sub: text(format!("{} · {}번", k.service.0, k.times), format!("{} · {}", k.service.1, if k.times == 1 { "once".into() } else { format!("{} times", k.times) })),
            badge: Some(badge.clone()),
            seen: Some((k.first, k.last)),
            ..Item::default()
        })
    });
    let items: Vec<Item> = items.collect();
    let check = if crashes > 0 {
        Check::found(ID, "R12", text(format!("최근 하루에 작업이 비정상 종료한 일이 {crashes}번 있었습니다"), format!("Tasks crashed {crashes} times in the last day")))
    } else if ongoing > 0 {
        Check::found(ID, "R11", text(format!("지금도 나는 오류가 {ongoing}가지 있습니다"), format!("{ongoing} {} of errors still {}", if ongoing == 1 { "kind" } else { "kinds" }, if ongoing == 1 { "comes" } else { "come" })))
    } else {
        Check::ok(ID, 'R', text("최근 하루에 오류가 있었지만 지금은 나지 않습니다", "There were errors in the last day, but none comes now"))
    };
    let check = check
        .fact("지금도 나는 오류", "Still coming", text(format!("{ongoing}가지"), ongoing.to_string()).json())
        .fact("마지막 오류", "Last error", at(kinds.iter().map(|k| k.last).max().unwrap_or(0)))
        .list("최근 하루의 오류", "Errors of the last day", items)
        .link("동작 로그 보기", "Open the operation log", "/settings/diagnostics?view=log");
    if crashes == 0 && ongoing == 0 {
        return check;
    }
    check
        .step("‘계속 남’ 표시가 있는 오류의 화면을 열어, 지금도 안 되는지 확인하세요.", "Open the screen of an error that is marked as still coming, and see whether it fails now.")
        .step("안 되거나 비정상 종료가 있었다면 진단 파일을 전달하세요. ‘멈춤’과 ‘재시작 때만’은 할 일이 없습니다.", "When it fails, or when a task crashed, hand over the diagnostic file. The others need nothing.")
}

/// Most important first. The code lists its causes in this order.
pub(super) fn assess(facts: &Facts) -> Vec<Check> {
    let mut all = vec![
        services(facts), database(facts), backup::backup(facts), collection(facts), alerts(facts), work(facts), jobs(facts), permissions(facts),
        monitoring(facts), ai(facts), outside(facts), version(facts), errors(facts),
    ];
    all.sort_by_key(|c| match c.state {
        State::Problem => 0,
        State::Attention => 1,
        State::Unknown => 2,
        State::Ok => 3,
    });
    all
}

pub(super) fn code_of(facts: &Facts, checks: &[Check]) -> HealthCode {
    let causes: Vec<&str> = checks.iter().filter_map(|c| c.cause).collect();
    HealthCode::new(&facts.version, &causes, checks.iter().filter(|c| c.state == State::Unknown).count())
}

/// Every part of a code with its meaning.
fn explain(code: &HealthCode) -> Vec<Value> {
    let part = |code: String, ko: String, en: String| json!({ "code": code, "meaning": { "ko": ko, "en": en } });
    let level = [("정상", "healthy"), ("주의", "attention"), ("문제", "problem")].get(usize::from(code.level)).copied().unwrap_or_default();
    let mut out = vec![
        part(code.level.to_string(), format!("전체 상태: {}", level.0), format!("Overall state: {}", level.1)),
    ];
    out.extend(code.findings.iter().map(|cause| {
        let area = health_code::area_of(cause).map_or(("", ""), |a| (a.1, a.2));
        let meaning = health_code::meaning_of(cause).map_or(("", ""), |m| (m.1, m.2));
        part(cause.clone(), format!("{} · {}", area.0, meaning.0), format!("{} · {}", area.1, meaning.1))
    }));
    if code.more > 0 {
        out.push(part(format!("+{}", code.more), format!("그 밖에 {}가지", code.more), format!("{} more", code.more)));
    }
    if code.unchecked > 0 {
        out.push(part(format!("U{}", code.unchecked), format!("확인하지 못한 점검 {}개", code.unchecked), format!("{} checks without a result", code.unchecked)));
    }
    let text = code.text();
    let shown = if code.version.is_empty() { ("0", "FDAI 버전 (기록 없음)", "FDAI version (not recorded)") } else { (code.version.as_str(), "FDAI 버전", "FDAI version") };
    out.push(part(shown.0.into(), shown.1.into(), shown.2.into()));
    out.push(part(health_code::FORMAT.into(), "코드 형식".into(), "Code format".into()));
    out.push(part(text.rsplit('-').next().unwrap_or_default().into(), "옮겨 적다 틀리면 드러나는 확인 글자".into(), "Check characters that show a copying mistake".into()));
    out
}

pub(super) fn report(facts: &Facts) -> Value {
    let checks = assess(facts);
    let code = code_of(facts, &checks);
    let state = match code.level {
        2 => State::Problem,
        1 => State::Attention,
        _ if code.unchecked > 0 => State::Unknown,
        _ => State::Ok,
    };
    json!({
        "checked_at": facts.now,
        "version": facts.version,
        "state": state.code(),
        "code": { "text": code.text(), "parts": explain(&code) },
        "checks": checks.iter().map(Check::json).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
#[path = "self_health_tests.rs"]
mod tests;
