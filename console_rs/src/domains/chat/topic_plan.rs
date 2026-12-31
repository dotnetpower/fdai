// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What to read when no model could read the question. A plain question about one kind of record, such as
//! how many vulnerabilities there are, is known by its words. It is answered from the complete records,
//! because the general evidence holds only the first rows of a list and no costs or jobs at all.

use super::*;
use crate::repos::chat::civil_date;
use fdai_domain_core::conversation_grounding::evidence_plan::{EvidenceLookup, EvidencePlan};

/// The space keeps out words such as "function call".
const ON_CALL: [&str; 6] = ["당번", "당직", "온콜", " on call", " on-call", " oncall"];

/// The words of each kind of record. The first kinds are the narrow ones.
const TOPICS: [(&str, &[&str]); 9] = [
    ("on_call", &ON_CALL),
    ("job", &["정기 작업", "정기작업", "regular job", "scheduled job"]),
    ("vulnerability", &["취약점", "취약 ", "취약한 패키지", "vulnerab", "cve"]),
    ("finding", &["규칙 위반", "정책 위반", "위반 건", "권장 사항", "rule violation", "violations", "recommendation"]),
    ("approval", &["승인", "approval"]),
    ("incident", &["인시던트", "사건", "incident"]),
    ("cost", &["비용", "요금", "지출", "cost", "spend", "spent"]),
    ("alert", &["알림", "경보", "alert"]),
    // Only what already happened, so that an order such as "삭제해 줘" is not read as a question.
    ("change", &["삭제했", "삭제한", "삭제된", "지웠", "지운", "바꿨", "바꾼", "바뀐", "바뀌었", "변경했", "변경한", "변경된", "변경 기록", "변경 이력", "만들었", "생성했", "생성된", "deleted", "changed", "created", "changes"]),
];

/// With one of these the word stands for a setting, a use of AI or an order, which these records do not hold.
const OTHER_MEANING: [&str; 12] = ["승인된 ", "승인한 모델", "허용", "토큰", "token", "채널", "channel", "설정", "setting", "텔레그램", "telegram", "approved "];
const OPEN: [&str; 8] = ["열린", "열려", "미해결", "진행 중", "진행중", "open", "unresolved", "ongoing"];
const CLOSED: [&str; 5] = ["닫힌", "해결된", "종료된", "closed", "resolved"];
const RESOURCES: [&str; 2] = ["리소스", "resource"];
const COUNTS: [&str; 10] = ["몇", "개수", "모두", "총", "애저", "azure", "many", "total", "number", "in"];

fn has(question: &str, words: &[&str]) -> bool {
    words.iter().any(|word| question.contains(word))
}

/// The calendar period or the span that the question names: `since`, `until` and the minutes back.
/// `today` is the Korean date in days since 1970.
fn period_of(question: &str, today: i64) -> (String, String, i64) {
    let day = |days: i64| {
        let (year, month, day) = civil_date(days);
        format!("{year:04}-{month:02}-{day:02}")
    };
    let first_of_month = |days: i64| days + 1 - civil_date(days).2;
    let first = first_of_month(today);
    // 1970-01-01 was a Thursday.
    let monday = today - (today + 3).rem_euclid(7);
    if has(question, &["지난달", "지난 달", "저번 달", "last month"]) {
        return (day(first_of_month(first - 1)), day(first - 1), 0);
    }
    if has(question, &["이번 달", "이번달", "this month"]) {
        return (day(first), String::new(), 0);
    }
    if has(question, &["지난주", "지난 주", "last week"]) {
        return (day(monday - 7), day(monday - 1), 0);
    }
    if has(question, &["이번 주", "이번주", "this week"]) {
        return (day(monday), String::new(), 0);
    }
    if has(question, &["어제", "yesterday"]) {
        return (day(today - 1), day(today - 1), 0);
    }
    if has(question, &["오늘", "today"]) {
        return (day(today), String::new(), 0);
    }
    for (units, minutes) in [(["시간", "hour"], 60_i64), (["일", "day"], 1440), (["주", "week"], 10_080), (["개월", "month"], 43_200)] {
        for unit in units {
            for (at, _) in question.match_indices(unit) {
                let digits: String = question[..at].trim_end().chars().rev().take_while(char::is_ascii_digit).collect();
                if let Ok(count @ 1..=400) = digits.chars().rev().collect::<String>().parse::<i64>() {
                    // "31일" after a month is a date and no span.
                    let is_date = unit == "일" && question[..at].trim_end().trim_end_matches(|c: char| c.is_ascii_digit()).trim_end().ends_with('월');
                    if !is_date {
                        return (String::new(), String::new(), (count * minutes).min(400 * 1440));
                    }
                }
            }
        }
    }
    (String::new(), String::new(), 0)
}

/// The Korean date now, in days since 1970.
pub(super) fn today() -> i64 {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    i64::try_from((seconds + 9 * 3600) / 86_400).unwrap_or(0)
}

/// Everyday names of the kinds that people count, with the type of the inventory. Longer names first.
const KINDS: [(&str, &str); 36] = [
    ("virtual machines", "compute.vm"), ("virtual machine", "compute.vm"), ("가상 머신", "compute.vm"), ("가상머신", "compute.vm"),
    ("private endpoints", "network.private-endpoint"), ("private endpoint", "network.private-endpoint"), ("프라이빗 엔드포인트", "network.private-endpoint"),
    ("storage accounts", "object-storage"), ("storage account", "object-storage"), ("스토리지 계정", "object-storage"), ("스토리지", "object-storage"),
    ("resource groups", "resource-group"), ("resource group", "resource-group"), ("리소스 그룹", "resource-group"),
    ("container apps", "compute.container-app"), ("container app", "compute.container-app"), ("컨테이너 앱", "compute.container-app"),
    ("container registries", "container-registry"), ("컨테이너 레지스트리", "container-registry"),
    ("virtual networks", "network.vnet"), ("가상 네트워크", "network.vnet"), ("vnets", "network.vnet"), ("vnet", "network.vnet"),
    ("public ips", "network.public-ip"), ("공용 ip", "network.public-ip"),
    ("load balancers", "network.load-balancer"), ("부하 분산 장치", "network.load-balancer"), ("로드 밸런서", "network.load-balancer"),
    ("key vaults", "secret-store"), ("key vault", "secret-store"), ("키 볼트", "secret-store"),
    ("disks", "disk"), ("디스크", "disk"), ("nsg", "network.nsg"), ("vms", "compute.vm"), ("vm", "compute.vm"),
];
const STATES: [(&str, &str); 8] = [
    ("중지된", "stopped"), ("꺼진", "stopped"), ("꺼져", "stopped"), ("stopped", "stopped"),
    ("실행 중", "running"), ("켜진", "running"), ("켜져", "running"), ("running", "running"),
];

/// The meanings of the known names in the text, which are taken out of it.
fn take_known(rest: &mut String, known: &[(&str, &str)]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (word, meaning) in known {
        if rest.contains(word) {
            *rest = rest.replace(word, " ");
            if !found.iter().any(|f| f == meaning) {
                found.push((*meaning).to_string());
            }
        }
    }
    found
}

/// Words of a count that do not narrow it. "운영" or "개발" would, as they can name an environment.
const NO_LIMIT: [&str; 31] = [
    "지금", "현재", "전체", "우리", "있어", "있나", "있지", "있는지", "알려", "알려줘", "보여줘", "말해줘", "줘", "야", "인가", "인지", "이야", "a", "the", "is", "are", "there", "do", "we", "have", "how", "now",
    "currently", "of", "me", "tell",
];
/// What is left of a word after its name was taken out of it.
const ENDINGS: [&str; 12] = ["이", "가", "은", "는", "인", "의", "을", "를", "도", "개", "대", "이나"];

/// The count of all resources, of one kind or of one state. `None` when a word stays that could narrow
/// the question, because the number would then answer another one.
fn count_of_resources(question: &str) -> Option<EvidenceLookup> {
    let mut rest = question.to_string();
    let (types, states) = (take_known(&mut rest, &KINDS), take_known(&mut rest, &STATES));
    let words: Vec<&str> = rest.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let is = |word: &str, known: &[&str]| known.iter().any(|k| if k.is_ascii() { word.trim_end_matches('s') == *k } else { word.starts_with(k) });
    let is_counter = |word: &str| ["개", "대"].iter().any(|e| word.strip_prefix(e).is_some_and(|rest| NO_LIMIT.contains(&rest)));
    let is_plain = (!types.is_empty() || words.iter().any(|w| is(w, &RESOURCES)))
        && words.iter().any(|w| is(w, &COUNTS))
        && words.iter().all(|w| is(w, &RESOURCES) || is(w, &COUNTS) || NO_LIMIT.contains(w) || ENDINGS.contains(w) || is_counter(w));
    is_plain.then(|| EvidenceLookup { source: String::from("resource"), types, states, ..EvidenceLookup::default() })
}

/// Reads the on-call schedule for a question that names it, also when the plan looked only at accounts or settings.
pub(super) fn add_on_call(plan: &mut EvidencePlan, question: &str) {
    let is_question = matches!(plan.intent.as_str(), "answer" | "chat");
    if is_question && has(&format!(" {}", question.to_lowercase()), &ON_CALL) && plan.lookups.iter().all(|lookup| lookup.source != "on_call") {
        plan.lookups.insert(0, EvidenceLookup { source: String::from("on_call"), ..EvidenceLookup::default() });
    }
}

/// The lookups for a question that names a kind of record in plain words, or `None`.
pub(super) fn plan_of_topic(question: &str, today: i64) -> Option<PlannedEvidence> {
    let question = format!(" {}", question.to_lowercase());
    if has(&question, &OTHER_MEANING) {
        return None;
    }
    let (since, until, last_minutes) = period_of(&question, today);
    let (open, closed) = (has(&question, &OPEN), has(&question, &CLOSED));
    let mut lookups: Vec<EvidenceLookup> = TOPICS
        .iter()
        .filter(|(_, words)| has(&question, words))
        .map(|(source, _)| {
            let timed = !matches!(*source, "job" | "vulnerability" | "on_call");
            let states = match *source {
                "alert" | "incident" if open != closed => vec![String::from(if open { "open" } else { "closed" })],
                _ => Vec::new(),
            };
            EvidenceLookup {
                source: (*source).to_string(),
                types: if *source == "change" { take_known(&mut question.clone(), &KINDS) } else { Vec::new() },
                states,
                since: if timed { since.clone() } else { String::new() },
                until: if timed { until.clone() } else { String::new() },
                last_minutes: if timed { last_minutes } else { 0 },
                ..EvidenceLookup::default()
            }
        })
        .take(3)
        .collect();
    // The regular jobs also collect alerts and vulnerabilities, so the job is what the question is about.
    // The person on call takes care of alerts and approvals, so the question is about the person.
    if lookups.first().is_some_and(|l| matches!(l.source.as_str(), "job" | "on_call")) {
        lookups.truncate(1);
    }
    if lookups.is_empty() {
        lookups.extend(count_of_resources(&question));
    }
    if lookups.is_empty() {
        return None;
    }
    let mut planned = PlannedEvidence::unread();
    planned.plan.reading = String::from("질문에 적힌 단어로 기록을 골랐습니다");
    planned.plan.lookups = lookups;
    Some(planned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(question: &str) -> Vec<String> {
        let today = 20_818; // Thursday, 2026-12-31
        plan_of_topic(question, today).map_or_else(Vec::new, |p| {
            p.plan.lookups.iter().map(|l| format!("{}:{}:{}:{}:{}", l.source, l.states.join(","), l.since, l.until, l.last_minutes)).collect()
        })
    }

    #[test]
    fn a_question_about_the_person_on_call_always_reads_the_schedule() {
        let sources = |intent: &str, question: &str| {
            let mut plan = PlannedEvidence::unread().plan;
            plan.intent = String::from(intent);
            plan.lookups = vec![EvidenceLookup { source: String::from("me"), ..EvidenceLookup::default() }];
            add_on_call(&mut plan, question);
            add_on_call(&mut plan, question);
            plan.lookups.into_iter().map(|lookup| lookup.source).collect::<Vec<_>>()
        };
        assert_eq!(sources("answer", "지금 당번이 누구인가요?"), ["on_call", "me"]);
        assert_eq!(sources("answer", "Who am I?"), ["me"]);
        assert_eq!(sources("change_resource", "당번 서버를 꺼 줘"), ["me"]);
    }

    #[test]
    fn a_plain_question_reads_the_complete_records_of_its_topic() {
        assert_eq!(read("지금 긴급 취약점이 몇 건이야?"), ["vulnerability::::0"]);
        assert_eq!(read("How many critical vulnerabilities are there?"), ["vulnerability::::0"]);
        assert_eq!(read("열린 알림이 몇 건이야?"), ["alert:open:::0"]);
        assert_eq!(read("닫힌 사건은 몇 건이야?"), ["incident:closed:::0"]);
        assert_eq!(read("승인 대기가 몇 건이야?"), ["approval::::0"]);
        assert_eq!(read("지금 당번이 누구인가요?"), ["on_call::::0"]);
        assert_eq!(read("Who is on call for alerts this week?"), ["on_call::::0"]);
        assert_eq!(read("On call now?"), ["on_call::::0"]);
        assert!(read("Which function calls the approval step?").iter().all(|lookup| !lookup.starts_with("on_call")));
        assert_eq!(read("정기 작업 중 취약점 수집이 실패했어?"), ["job::::0"]);
        assert_eq!(read("리소스가 모두 몇 개야?"), ["resource::::0"]);
        assert_eq!(read("How many resources are there in total?"), ["resource::::0"]);
    }

    #[test]
    fn a_kind_or_a_state_is_counted_only_when_nothing_else_narrows_it() {
        let read = |question: &str| plan_of_topic(question, 20_818).map(|p| (p.plan.lookups[0].types.join(","), p.plan.lookups[0].states.join(",")));
        let of = |kind: &str, state: &str| Some((kind.to_string(), state.to_string()));
        assert_eq!(read("VM이 몇 대야?"), of("compute.vm", ""));
        assert_eq!(read("중지된 가상 머신이 몇 대야?"), of("compute.vm", "stopped"));
        assert_eq!(read("How many VMs are running?"), of("compute.vm", "running"));
        assert_eq!(read("스토리지 계정은 모두 몇 개야?"), of("object-storage", ""));
        assert_eq!(read("중지된 리소스가 몇 개야?"), of("", "stopped"));
        assert_eq!(read("리소스 그룹이 몇 개야?"), of("resource-group", ""));
        assert_eq!(read("How many virtual machines do we have?"), of("compute.vm", ""));
        for narrowed in ["암호화 안 된 디스크가 몇 개야?", "개발 VM이 몇 대야?", "운영 VM이 몇 대야?", "GPU VM이 몇 대 있어?", "중지된 이상한 리소스가 몇 개야?"] {
            assert_eq!(read(narrowed), None, "{narrowed}");
        }
    }

    #[test]
    fn what_happened_is_read_from_the_changes_and_an_order_is_not() {
        assert_eq!(read("누가 최근에 삭제했어?"), ["change::::0"]);
        assert_eq!(read("어제 바뀐 거 알려줘"), ["change::2026-12-30:2026-12-30:0"]);
        assert!(read("vm-app-01 삭제해 줘").is_empty() && read("리소스 그룹 만들어 줘").is_empty());
        let of_kind = plan_of_topic("지난주에 VM 누가 지웠어?", 20_818).expect("plan");
        assert_eq!(of_kind.plan.lookups[0].types, ["compute.vm"]);
    }

    #[test]
    fn the_named_period_is_kept() {
        assert_eq!(read("이번 달 비용이 얼마야?"), ["cost::2026-12-01::0"]);
        assert_eq!(read("지난달 비용은?"), ["cost::2026-11-01:2026-11-30:0"]);
        assert_eq!(read("지난주 비용은?"), ["cost::2026-12-21:2026-12-27:0"]);
        assert_eq!(read("What did we spend in the last 7 days?"), ["cost::::10080"]);
        assert_eq!(read("어제 알림 몇 건?"), ["alert::2026-12-30:2026-12-30:0"]);
        assert_eq!(read("12월 31일 알림 몇 건?"), ["alert::::0"], "a date is no span of 31 days");
    }

    #[test]
    fn what_these_records_do_not_hold_is_not_guessed() {
        for question in ["승인된 AI 모델이 뭐야?", "알림 채널 설정이 어디 있어?", "공인 주소가 있는 VM이 몇 대야?", "vm-app-01이 켜져 있어?", "westus2에 VM이 몇 대야?", "안녕", "이번 달 토큰 비용은?"] {
            assert!(read(question).is_empty(), "{question}");
        }
    }
}
