// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use serde_json::json;

const LINK: &str = "https://console.example.com/operations/live?alert=7c1e04ab93d2f586";

fn deletion() -> AlertMail<'static> {
    AlertMail {
        alert_id: "7c1e04ab93d2f586",
        severity: "critical",
        kind: "fdai.mon.ex-12",
        source: "mandatory_monitoring_observer",
        title: "[shadow] One caller deleted 94 distinct resources within 10 minutes",
        summary: "한 호출자가 10분 안에 서로 다른 리소스 94개를 삭제했습니다. 이어서 다른 리소스 그룹에서도 삭제했습니다: rg-b. [actor=ops@example.com; caller=ops@example.com; distinct_deletes_10m=94; sample_resources=/subscriptions/s/resourcegroups/rg-a/providers/x/y/one,/subscriptions/s/resourcegroups/rg-a/providers/x/y/two,/subscriptions/s/resourcegroups/rg-a/providers/x/y/three (+91)]",
        resource_id: "/subscriptions/s/resourcegroups/rg-a/providers/Microsoft.Network/privateDnsZones/zone",
        observed_at: "2026-12-29T17:35:13Z",
        console_url: LINK,
        ..AlertMail::default()
    }
}

fn rule() -> AlertMail<'static> {
    AlertMail {
        alert_id: "b20f7a916ce4d358",
        severity: "high",
        kind: "forseti_opa_violation",
        source: "pantheon_forseti_opa",
        title: "secret-store.diagnostic-settings-required",
        summary: "secret-store.diagnostic-settings-required - kv-a (no_diagnostic_settings)",
        resource_id: "scope-0123/resource-group/rg-a/providers/microsoft.keyvault/vaults/kv-a",
        rule: Some("secret-store.diagnostic-settings-required"),
        observed_at: "2026-12-29T17:14:25Z",
        console_url: LINK,
        ..AlertMail::default()
    }
}

fn row<'a>(rows: &'a [(&'static str, String)], label: &str) -> Option<&'a str> {
    rows.iter().find(|(l, _)| *l == label).map(|(_, v)| v.as_str())
}

#[test]
fn an_alert_says_what_happened_and_keeps_codes_for_the_record() {
    let alert = ChatAlert::of_alert(&deletion(), Some("shop-production"), Reach::Anywhere);
    assert_eq!(alert.title, "짧은 시간에 많은 리소스 삭제");
    assert_eq!(alert.lead, "한 호출자가 10분 안에 서로 다른 리소스 94개를 삭제했습니다. 이어서 다른 리소스 그룹에서도 삭제했습니다: rg-b.");
    assert_eq!(row(&alert.facts, "구독"), Some("shop-production"));
    assert_eq!(row(&alert.facts, "대상"), Some("rg-a"));
    assert_eq!(row(&alert.facts, "실행 계정"), Some("ops@example.com"));
    assert_eq!(row(&alert.facts, "발견 시각"), Some("2026-12-30 02:35 KST"));
    assert_eq!(row(&alert.trace, "삭제된 리소스"), Some("one, two 외 92개"));
    assert_eq!(row(&alert.trace, "규칙 상태"), Some("시험 중"));
    assert!(alert.todo.contains("해당 계정의 접근을 먼저 막으세요"), "{}", alert.todo);

    let alert = ChatAlert::of_alert(&rule(), None, Reach::Anywhere);
    assert_eq!((alert.title.as_str(), alert.lead.as_str()), ("Key Vault 접근 기록 없음", "비밀값이 유출되어도 추적하기 어렵습니다."));
    assert_eq!((row(&alert.facts, "구독"), row(&alert.facts, "대상"), row(&alert.facts, "리소스 그룹")), (None, Some("kv-a"), Some("rg-a")));
    let english = ChatAlert::of_alert(&AlertMail { lang: MailLang::En, ..deletion() }, None, Reach::Anywhere);
    assert_eq!(english.title, "Many resources deleted in a short time");
    assert!(!english.plain().chars().any(is_hangul), "{}", english.plain());
}

#[test]
fn measured_values_leave_the_title_but_not_the_details() {
    let alert = ChatAlert::of_alert(
        &AlertMail {
            kind: "fdai.mon.ex-04",
            title: "[shadow] Outbound internet egress anomaly",
            summary: "인터넷 방향 통신 이상 탐지 (목적지=`a.example.com`, 전송량=0B). [actor=azure_firewall; destination=a.example.com]",
            resource_id: "10.0.0.4",
            ..deletion()
        },
        None,
        Reach::Private,
    );
    assert_eq!(alert.title, "인터넷으로 나가는 통신 이상");
    assert_eq!(alert.points, ["FDAI의 필수 점검에서 확인했습니다."]);
    assert_eq!(row(&alert.trace, "측정값"), Some("인터넷 방향 통신 이상 탐지 (목적지=a.example.com, 전송량=0B)."));
    assert_eq!((row(&alert.facts, "대상"), row(&alert.facts, "실행 계정")), (Some("10.0.0.4"), None));
    assert_eq!(without_values("a (b (c, d): `e`) f (g) h"), "a f (g) h");
    assert_eq!(without_values("open ( bracket"), "open ( bracket");
}

#[test]
fn a_reader_sees_the_resource_and_never_a_number_of_fdai() {
    let name = |id| place(id).name;
    assert_eq!(name("/subscriptions/s/resourceGroups/g/providers/Microsoft.Web/sites/app/slots/x/config/web"), Some("app"));
    assert_eq!(name("scope-1/resource-group/g/providers/microsoft.keyvault/vaults/kv/providers/microsoft.authorization/roleassignments/1"), Some("kv"));
    assert_eq!(name("/subscriptions/s/resourceGroups/g/providers/Microsoft.Authorization/locks/l"), None);
    assert_eq!(name("scope-1/resource-group/g/microsoft.storage/storageaccounts/st"), Some("st"));
    for own in ["service-health:scope-1:2", "/subscriptions/s", "scope-network/nsg", ""] {
        assert_eq!(name(own), None, "{own}");
    }
}

#[test]
fn where_the_console_opens_decides_what_a_message_offers() {
    assert_eq!(Reach::of("", "public", LINK), Reach::Anywhere);
    assert_eq!(Reach::of("auto", "full-private", LINK), Reach::Private);
    assert_eq!(Reach::of("anywhere", "full-private", LINK), Reach::Anywhere);
    assert_eq!(Reach::of("private", "public", LINK), Reach::Private);
    for inside in ["https://app.internal.blue.azurecontainerapps.io/x", "https://10.0.0.4/x", "https://console/x"] {
        assert_eq!(Reach::of("auto", "", inside), Reach::Private, "{inside}");
    }
    for none in ["/operations/live?alert=1", "http://127.0.0.1:5290/x", "https://localhost/x", ""] {
        assert_eq!(Reach::of("anywhere", "", none), Reach::Unknown, "{none}");
    }

    let send = |reach, chat| telegram_message(&ChatAlert::of_alert(&deletion(), None, reach), chat, TelegramStyle::of("", chat));
    let (method, open) = send(Reach::Anywhere, "42");
    assert_eq!(method, "sendRichMessage");
    assert_eq!(open["reply_markup"]["inline_keyboard"], json!([[{ "text": "콘솔에서 확인하기", "url": LINK, "style": "primary" }]]));
    let (_, private) = send(Reach::Private, "42");
    let rows = &private["reply_markup"]["inline_keyboard"];
    assert_eq!(rows[0][0]["callback_data"], "detail:7c1e04ab93d2f586");
    assert_eq!(rows[1][0]["text"], "콘솔 열기 (사내망)");
    // Nobody in a group can ask back, so the message brings the details.
    let (method, group) = send(Reach::Private, "-100");
    assert_eq!((method, group["reply_markup"]["inline_keyboard"].as_array().map(Vec::len)), ("sendMessage", Some(1)));
    assert!(group["text"].as_str().is_some_and(|t| t.contains("지금 할 일")));
    let (_, nowhere) = send(Reach::Unknown, "-100");
    let text = nowhere["text"].as_str().unwrap_or_default();
    assert!(text.split_once("추적 정보").is_some_and(|(seen, record)| !seen.contains("콘솔 공개 주소") && record.contains("콘솔 공개 주소")), "{text}");
    assert!(nowhere.get("reply_markup").is_none() && !nowhere.to_string().contains("https://"));
}

#[test]
fn a_refused_format_has_two_simpler_ones_behind_it() {
    let alert = ChatAlert::of_alert(&deletion(), None, Reach::Anywhere);
    let (_, rich) = telegram_message(&alert, "42", TelegramStyle::Rich);
    let rest = rich[FALLBACKS].as_array().cloned().unwrap_or_default();
    assert_eq!(rest.len(), 2);
    assert_eq!((&rest[0]["parse_mode"], &rest[1]["parse_mode"]), (&json!("HTML"), &Value::Null));
    assert!(rest[1]["text"].as_str().is_some_and(|t| t.ends_with(LINK)));
}

#[test]
fn names_cannot_add_markup() {
    let hostile = AlertMail { title: "<b>x</b> [y](https://evil.example) *z*", summary: "", kind: "k", source: "s", ..deletion() };
    let alert = ChatAlert::of_alert(&hostile, Some("a<b>&\"c"), Reach::Anywhere);
    for style in [TelegramStyle::Rich, TelegramStyle::Basic] {
        let (_, body) = telegram_message(&alert, "42", style);
        let html = body["rich_message"]["html"].as_str().or_else(|| body["text"].as_str()).unwrap_or_default();
        assert!(html.contains("&lt;b&gt;x") && html.contains("a&lt;b&gt;&amp;&quot;c"), "{html}");
    }
    assert!(slack_message(&alert).to_string().contains("a&lt;b&gt;&amp;"));
    assert!(teams_card(&alert).to_string().contains(r"\\[y\\]"));
}

#[test]
fn slack_and_teams_stay_inside_the_limits_of_their_cards() {
    let long = "가".repeat(5000);
    let alert = ChatAlert::of_alert(&AlertMail { summary: &long, ..deletion() }, Some(&long), Reach::Private);
    let slack = slack_message(&alert);
    let blocks = slack["blocks"].as_array().cloned().unwrap_or_default();
    let chars = |v: &Value| v.as_str().map_or(0, |s| s.chars().count());
    assert!(chars(&blocks[0]["text"]["text"]) <= 150);
    assert!(blocks.iter().all(|b| chars(&b["text"]["text"]) <= 3000));
    assert!(blocks.iter().any(|b| b["text"]["text"].as_str().is_some_and(|t| t.contains("지금 할 일"))));

    let card = |reach| teams_card(&ChatAlert::of_alert(&rule(), None, reach))["attachments"][0]["content"]["actions"].clone();
    assert_eq!((&card(Reach::Anywhere)[0]["type"], &card(Reach::Anywhere)[1]["title"]), (&json!("Action.OpenUrl"), &json!("추적 정보")));
    assert_eq!((&card(Reach::Private)[0]["title"], &card(Reach::Private)[1]["title"]), (&json!("자세히 보기"), &json!("콘솔 열기 (사내망)")));
    assert_eq!(card(Reach::Unknown).as_array().map(Vec::len), Some(1));
}

#[test]
fn a_live_signal_loses_its_marks_and_names_the_next_step() {
    let signal = SignalText {
        source: "subscription_shield",
        severity: "critical",
        title: "[FDAI CRITICAL][AP-01] 구독 공격 경로 탐지 — 핵심 차단점: vm-a",
        body: "vm-a에 외부에서 접근할 수 있습니다 | 공격 경로: internet -> vm-a | 권장 승인 조치(Shadow 모드, 자동변경 없음): `x` (`vm-a`) | MITRE: T1190",
        action: "restrict_nsg",
        console_url: LINK,
        ..SignalText::default()
    };
    let alert = ChatAlert::of_signal(&signal, None, Reach::Anywhere);
    assert!(alert.title.starts_with("구독 공격 경로 탐지"), "{}", alert.title);
    assert_eq!(alert.points.len(), 2);
    assert_eq!(row(&alert.trace, "규칙"), Some("AP-01"));
    let own = ChatAlert::of_signal(&SignalText { body: "꺼져 있습니다. | 대상: kv-a · Key Vault | 할 일: 켜세요.", ..signal }, None, Reach::Anywhere);
    assert_eq!((own.todo.as_str(), own.points.len()), ("켜세요.", 2));
    let done = ChatAlert::of_signal(&SignalText { severity: "resolved", ..signal }, None, Reach::Anywhere);
    assert!(done.heading().starts_with("✅ 해결됨") && done.todo == "할 일이 없습니다.");
}

/// The rules screen of the Console and the channels name a problem in the same words.
#[test]
fn the_words_of_the_rules_are_those_of_the_console() {
    let screen = include_str!("../../../../../../console_rs/templates/shared/rule-problems.js");
    let words: BTreeMap<String, Value> = serde_json::from_str(include_str!("../rule_words.json")).unwrap_or_default();
    let problems = screen.split_once("const PROBLEM = {").map_or("", |(_, rest)| rest.split("\n    };").next().unwrap_or(rest));
    let mut seen = 0;
    for line in problems.lines() {
        let Some((id, rest)) = line.trim().strip_prefix('"').and_then(|l| l.split_once("\": [")) else { continue };
        seen += 1;
        for lang in ["ko", "en"] {
            let known: Vec<String> = serde_json::from_value(words.get(id).map(|w| w[lang].clone()).unwrap_or_default()).unwrap_or_default();
            assert_eq!(known.len(), 4, "add {id} to rule_words.json");
            for word in known.iter().filter(|w| !w.is_empty()) {
                assert!(rest.contains(&serde_json::to_string(word).unwrap_or_default()), "{id}: {word}");
            }
        }
    }
    assert!(seen > 15, "{seen}");
}

/// Azure writes its titles in English. The messages use the Korean ones of the screens.
#[test]
fn the_titles_of_policies_and_recommendations_are_those_of_the_console() {
    let screen = include_str!("../../../../../../console_rs/templates/shared/rule-text.js");
    let table = |start: &'static str| {
        let lines = screen.lines().skip_while(move |line| !line.contains(start)).skip(1);
        lines.take_while(|line| !line.trim_start().starts_with(['}', ']'])).map(|line| (line.trim_start(), line.split('"').skip(1).step_by(2).collect::<Vec<_>>()))
    };
    let known = super::titles::tables();
    let rules = table("const OPS_RULE_TEXT").filter(|(_, row)| row.len() == 3).map(|(_, row)| (row[0].to_string(), [row[1].to_string(), row[2].to_string()]));
    assert_eq!(known.rules, rules.collect(), "copy the rules of rule-text.js to title_words.json");
    let policies = table("const AZURE_POLICY_DEF_KO").filter(|(_, row)| row.len() == 2).map(|(_, row)| (row[0].to_string(), row[1].to_string()));
    assert_eq!(known.policies, policies.collect(), "copy the policies of rule-text.js to title_words.json");
    let mut titles: Vec<(String, String)> = Vec::new();
    for (line, row) in table("const DEFENDER_TITLE_KO") {
        // A pattern that excludes something is for the cut IDs of the screens.
        let Some(pattern) = line.strip_prefix("[/^").filter(|_| !line.contains("(?!")) else { continue };
        let pattern = pattern.strip_prefix(r"(?:\[Preview\]:\s*)?").unwrap_or(pattern).replace(r"\.", ".");
        let start = pattern.split(['(', '[', '\\', '$', '/']).next().unwrap_or_default().to_lowercase();
        let title = (start, row.last().unwrap_or(&"").to_string());
        assert!(title.0.len() > 24, "{title:?}");
        if !titles.contains(&title) {
            titles.push(title);
        }
    }
    assert_eq!(known.titles, titles, "copy the titles of rule-text.js to title_words.json");
}

#[test]
fn chat_mail_and_digest_name_a_recommendation_in_korean() {
    let title_of = |title: &str, lang: MailLang| {
        let alert = AlertMail { kind: "cloud_security_posture_drift", severity: "high", title, summary: "x on y", source: "defender_for_cloud", resource_id: "y", lang, ..AlertMail::default() };
        let chat = ChatAlert::of_alert(&alert, None, Reach::Unknown).title().to_string();
        assert_eq!(super::super::headline(&alert).0, chat, "mail and chat");
        assert!(super::super::render_alert_mail(&alert).html.contains(&super::super::escape(&chat)));
        chat
    };
    for (title, ko) in [
        ("Key Vault secrets should have an expiration date", "Key Vault 비밀 만료일 미설정"),
        ("Azure Policy NonCompliant: Key Vault secrets should have an expiration date", "Key Vault 비밀 만료일 미설정"),
        ("Azure Policy NonCompliant: 98728c90-32c7-4049-8429-847dc0f4fe37", "Key Vault 비밀 만료일 설정 미준수"),
        ("Azure Policy NonCompliant: [Preview]: Guest Attestation extension should be installed on supported machines", "VM 게스트 증명 확장 미설치"),
        ("Microsoft Defender for Azure SQL Database servers should be enabled", "Azure SQL Database servers용 Microsoft Defender 보호 플랜 비활성화"),
        ("object-storage.min-tls-version", "스토리지 최소 TLS 버전 기준 미준수"),
        ("Widgets should rotate their keys", "Widgets should rotate their keys"),
    ] {
        assert_eq!(title_of(title, MailLang::Ko), ko);
    }
    assert_eq!(title_of("Azure Policy NonCompliant: Key Vault secrets should have an expiration date", MailLang::En), "Key Vault secrets should have an expiration date");
    let change = AlertMail { kind: "agent_issue", severity: "high", title: "An approved change failed", source: "agents", ..AlertMail::default() };
    let told = ChatAlert::of_alert(&change, None, Reach::Unknown);
    assert_eq!((told.title(), told.todo.contains("감사")), ("승인한 변경이 실패함", false), "nobody changed a record");
    assert_eq!(title_of("object-storage.min-tls-version", MailLang::En), "Storage minimum TLS version not met");
}

#[test]
fn a_service_health_alert_names_everything_that_it_affects() {
    let facts = super::super::HealthFacts {
        event_type: String::from("ServiceIssue"),
        event_id: String::from("AAA-1"),
        title: String::from("Example outage"),
        subscriptions: vec![String::from("Example production"), String::from("Example test")],
        services: vec![String::from("Virtual Machines")],
        ..Default::default()
    };
    let (title, summary) = (facts.alert_title(), facts.summary());
    let alert = AlertMail {
        alert_id: "abc1234567890def",
        severity: "critical",
        kind: "service_health_outage",
        title: &title,
        summary: &summary,
        resource_id: "service-health:scope-0123:abcdef",
        observed_at: "2026-12-25T15:43:10Z",
        ..AlertMail::default()
    };
    let text = ChatAlert::of_alert(&alert, Some("one"), Reach::Anywhere).plain();
    for expected in ["Azure 서비스 장애: Example outage", "영향받는 구독: Example production, Example test", "영향받는 서비스: Virtual Machines", "발견 시각"] {
        assert!(text.contains(expected), "{expected} in {text}");
    }
    assert!(!text.contains("scope-") && !text.contains("구독: one"), "{text}");
}

fn group(count: usize) -> String {
    (0..count).fold(String::from("Subscription: shop-production"), |text, n| format!("{text}\n- vm-{n:03} (rg-a)"))
}

fn outages<'a>(title: &'a str, summary: &'a str) -> AlertMail<'a> {
    AlertMail {
        alert_id: "7c1e04ab93d2f586",
        severity: "critical",
        kind: "resource_health_outage",
        source: "observation_campaign_collectors",
        title,
        summary,
        resource_id: "shop-production",
        observed_at: "2026-12-29T17:35:13Z",
        console_url: LINK,
        ..AlertMail::default()
    }
}

#[test]
fn several_alerts_become_a_table_and_the_rest_unfolds() {
    let summary = group(8);
    let alert = ChatAlert::of_alert(&outages("Azure Resource Health: unplanned outages (8)", &summary), Some("shop-production"), Reach::Private);
    assert_eq!(alert.title, "리소스 장애 8건");
    assert_eq!((row(&alert.facts, "구독"), row(&alert.facts, "대상"), row(&alert.trace, "알림 번호")), (Some("shop-production"), None, None));
    assert_eq!(row(&alert.facts, "리소스 그룹"), Some("rg-a"));

    let (method, rich) = telegram_message(&alert, "1", TelegramStyle::Rich);
    let html = rich["rich_message"]["html"].as_str().unwrap_or_default();
    assert_eq!(method, "sendRichMessage");
    assert!(html.contains("<tr><th>리소스</th></tr><tr><td>vm-000</td></tr>"), "{html}");
    let (seen, folded) = html.split_once("<details><summary>나머지 3건 보기</summary><table").unwrap_or_default();
    assert!(seen.contains("vm-004") && !seen.contains("vm-005") && folded.contains("vm-007"), "{html}");
    assert!(!rich.to_string().contains("callback_data"), "one alert cannot tell the details of all");

    let basic = telegram_message(&alert, "-1", TelegramStyle::Basic).1["text"].to_string();
    assert!(basic.contains("• vm-004\\n") && basic.contains("<blockquote expandable><b>나머지 3건 보기</b>"), "{basic}");
    assert!(slack_message(&alert).to_string().contains("• *vm-007*"));

    let card = teams_card(&alert);
    let content = &card["attachments"][0]["content"];
    assert_eq!(content["actions"][0]["targetElements"], json!(["items"]));
    let rest = content["body"].as_array().and_then(|body| body.iter().find(|part| part["id"] == "items")).map(|part| part["items"].as_array().map_or(0, Vec::len));
    assert_eq!(rest, Some(3));
    assert!(alert.plain().contains("- vm-007\n"));
}

#[test]
fn a_long_list_fits_every_channel_and_counts_the_rest() {
    let summary = group(400) + "\n- and 100 more in the Console";
    let alert = ChatAlert::of_alert(&outages("Azure Resource Health: unplanned outages (500)", &summary), None, Reach::Private);
    assert_eq!(alert.title, "리소스 장애 500건");
    let (_, basic) = telegram_message(&alert, "-1", TelegramStyle::Basic);
    assert!(basic["text"].as_str().is_some_and(|text| text.chars().count() < 4_096));
    let (_, rich) = telegram_message(&alert, "1", TelegramStyle::Rich);
    assert!(rich["rich_message"]["html"].as_str().is_some_and(|html| html.chars().count() < 32_768 && html.contains("외 400건은")), "{rich}");
    assert!(teams_card(&alert).to_string().len() < 28_000);
    let slack = slack_message(&alert);
    assert!(slack["blocks"].as_array().is_some_and(|all| all.iter().all(|block| block["text"]["text"].as_str().map_or(0, str::len) <= 3_000)));
    assert!(alert.plain().chars().count() < 4_096);
}

#[test]
fn every_azure_check_has_its_own_columns_and_words() {
    let read = |kind: &'static str, title: &str, summary: &str, lang| {
        ChatAlert::of_alert(&AlertMail { lang, kind, ..outages(title, summary) }, None, Reach::Anywhere)
    };
    let jobs = "Subscription: s\n- sql-a (vault-a): Backup, started 2026-12-29T17:35:13Z\n- an item without a name: Restore, started 2026-12-29T17:36:13Z";
    let alert = read("backup_job_failure", "Azure Backup jobs failed (2)", jobs, MailLang::Ko);
    assert_eq!(alert.title, "백업 작업 실패 2건");
    let items = alert.items.unwrap_or_else(|| panic!("a list"));
    assert_eq!(items.rows, [["sql-a\nvault-a", "백업", "2026-12-30 02:35 KST"], ["이름 없는 항목", "복원", "2026-12-30 02:36 KST"]]);
    let ports = "Subscription: s\n- nsg-a (rg-a): rule allow-all, every port\n- nsg-b (rg-b): rule admin, port 22, 3389";
    let alert = read("nsg_risky_port", "Risky ports open to the internet (2)", ports, MailLang::En);
    let items = alert.items.clone().unwrap_or_else(|| panic!("a list"));
    assert_eq!(items.rows, [["nsg-a\nrg-a", "allow-all", "Every port"], ["nsg-b\nrg-b", "admin", "22 (SSH), 3389 (RDP)"]]);
    assert!(!alert.plain().chars().any(is_hangul));
    assert!(alert.plain().contains("- nsg-a · rg-a · allow-all"));
    assert!(telegram_message(&alert, "1", TelegramStyle::Rich).1.to_string().contains("<td>nsg-a<br><i>rg-a</i></td>"));
    assert!(slack_message(&alert).to_string().contains("• *nsg-a* · rg-a · allow-all"));
    assert!(!teams_card(&alert).to_string().contains("nsg-a\\n"), "two texts, because Teams may join the lines");

    let one = read("nsg_risky_port", "Risky port open to the internet: rule admin", "Inbound rule admin (priority 100) lets any internet address reach port 22 over TCP.", MailLang::Ko);
    assert_eq!((one.lead.as_str(), one.items.is_none()), ("규칙 admin: 모든 인터넷 주소에서 접속할 수 있습니다. 열린 포트: 22 (SSH)", true));
    let one = read("backup_job_failure", "Azure Backup job failed: sql-a", "Last failed job of sql-a (vault-a): Backup, started 2026-12-29T17:35:13Z.", MailLang::Ko);
    assert_eq!(one.lead, "sql-a (vault-a): 2026-12-30 02:35 KST에 시작한 백업 작업이 실패했습니다.");
}

#[test]
fn what_runs_out_names_how_much_is_left() {
    let read = |title: &str, summary: &str, lang| {
        ChatAlert::of_alert(&AlertMail { lang, kind: "capacity_running_out", ..outages(title, summary) }, None, Reach::Anywhere)
    };
    let list = "Subscription: s\n- snet-a (vnet-a): subnet, 56 of 59 used (94%)\n- Total Regional vCPUs (koreacentral): quota, 90 of 100 used (90%)\n- nat-a (rg-a): NAT gateway, 120 failed in an hour";
    let alert = read("Quotas, addresses and outbound ports that run out (3)", list, MailLang::Ko);
    assert_eq!(alert.title, "거의 다 쓴 할당량·주소·연결 포트 3건");
    let items = alert.items.unwrap_or_else(|| panic!("a list"));
    assert_eq!(items.rows, [["snet-a\nvnet-a", "서브넷 주소", "59 중 56 사용 (94%)"], ["Total Regional vCPUs\nkoreacentral", "할당량", "100 중 90 사용 (90%)"], ["nat-a\nrg-a", "NAT 게이트웨이", "한 시간에 120번 연결 실패"]]);
    let one = read("Almost used up: snet-a", "snet-a (vnet-a): subnet, 56 of 59 used (94%).", MailLang::Ko);
    assert_eq!((one.title.as_str(), one.lead.as_str()), ("서브넷 주소를 거의 다 썼습니다", "snet-a (vnet-a): 59 중 56 사용 (94%)."));
    assert_eq!(read("Almost used up: fw-a", "fw-a (rg-a): firewall, 92% used.", MailLang::Ko).title, "방화벽의 연결 포트를 거의 다 썼습니다");
    assert_eq!(read("Almost used up: Total Regional vCPUs", "Total Regional vCPUs (koreacentral): quota, 90 of 100 used (90%).", MailLang::Ko).title, "할당량을 거의 다 썼습니다");
    assert_eq!(read("Outbound connections fail: nat-a", "nat-a (rg-a): NAT gateway, 120 failed in an hour.", MailLang::En).title, "Outbound connections fail");
    let one = read("Outbound connections fail: web-a", "web-a (rg-a): App Service, 83 failed in an hour.", MailLang::Ko);
    assert_eq!(one.lead, "web-a (rg-a): 한 시간에 83번 연결 실패. 연결 포트가 모자랄 때 이렇게 됩니다.");
    let one = read("Almost used up: chat", "chat (ai-a): AI model of FDAI, 180000 of 200000 tokens a minute used (90%).", MailLang::Ko);
    assert_eq!((one.title.as_str(), one.lead.as_str()), ("FDAI가 쓰는 AI 모델의 분당 한도를 거의 다 썼습니다", "chat (ai-a): 분당 토큰 200000 중 180000 사용 (90%)."));
    let one = read("Requests are refused: chat", "chat (ai-a): AI model, 30 of 100 refused in an hour.", MailLang::Ko);
    assert_eq!((one.title.as_str(), one.lead.as_str()), ("AI 모델이 요청을 거절합니다", "chat (ai-a): 한 시간에 요청 100번 중 30번 거절. 이 모델을 쓰는 앱이 답을 받지 못합니다."));
}

#[test]
fn an_end_date_names_the_thing_its_place_and_whether_it_is_over() {
    let read = |title: &str, summary: &str, lang| {
        ChatAlert::of_alert(&AlertMail { lang, kind: "credential_expiring", ..outages(title, summary) }, None, Reach::Anywhere)
    };
    let list = "Subscription: s\n- api-key (kv-a): secret, ends 2027-01-03T09:00:00Z\n- shop (rg-web): certificate, ended 2026-12-30T09:00:00Z";
    let title = "Certificates, secrets and keys that end soon or have ended (2)";
    let alert = read(title, list, MailLang::Ko);
    assert_eq!(alert.title, "끝나 가거나 이미 끝난 인증서·비밀·키 2건");
    let items = alert.items.unwrap_or_else(|| panic!("a list"));
    assert_eq!(items.rows, [["api-key\nkv-a", "비밀", "2027-01-03 18:00 KST"], ["shop\nrg-web", "인증서", "2026-12-30 18:00 KST (끝남)"]]);
    assert!(!read(title, list, MailLang::En).plain().chars().any(is_hangul));
    let one = read("The secret ends soon: api-key", "The secret api-key (kv-a) ends at 2027-01-03T09:00:00Z.", MailLang::Ko);
    assert_eq!(one.title, "비밀 사용 기간이 곧 끝납니다");
    assert!(one.lead.starts_with("api-key (kv-a): 2027-01-03 18:00 KST에 끝납니다."), "{}", one.lead);
    let one = read("The key has ended: sign", "The key sign (kv-a) ended at 2026-12-30T09:00:00Z.", MailLang::En);
    assert_eq!(one.title, "A key has ended");
}

#[test]
fn a_live_signal_of_a_check_gets_the_same_words() {
    let signal = SignalText {
        source: "observation_campaign:resource_health_degraded",
        severity: "high",
        title: "Azure Resource Health: resource degraded",
        body: "Resource reported Degraded from Microsoft.ResourceHealth (cause: PlatformInitiated)\nResource: vm-a (rg-a)\nSubscription: shop",
        console_url: LINK,
        ..SignalText::default()
    };
    let alert = ChatAlert::of_signal(&signal, Some("shop"), Reach::Anywhere);
    assert_eq!(alert.title, "리소스 성능이 떨어졌습니다");
    assert_eq!((row(&alert.facts, "대상"), row(&alert.facts, "리소스 그룹"), row(&alert.facts, "구독")), (Some("vm-a"), Some("rg-a"), Some("shop")));
    let summary = group(2);
    let list = SignalText { source: "observation_campaign:resource_health_outage", title: "Azure Resource Health: unplanned outages (2)", body: &summary, ..signal };
    assert!(ChatAlert::of_signal(&list, None, Reach::Anywhere).items.is_some());
}

#[test]
fn a_return_to_an_older_version_is_understood_at_once() {
    let mail = |lang| AlertMail {
        lang,
        kind: "fdai_installation_downgrade",
        source: "azure_inventory_observer",
        title: "FDAI was returned to an older version",
        summary: "FDAI went back from version 0.7.24 to 0.7.18. The account that installed FDAI made these changes. [items=update:microsoft.app/containerapps/ca-core]",
        resource_id: "/subscriptions/s/resourcegroups/rg-a",
        ..deletion()
    };
    let alert = ChatAlert::of_alert(&mail(MailLang::Ko), None, Reach::Anywhere);
    assert_eq!((alert.title.as_str(), alert.lead.as_str()), ("FDAI를 예전 버전으로 되돌렸습니다", "이전 버전: 0.7.24, 지금 버전: 0.7.18"));
    assert!(alert.todo.starts_with("직접 되돌렸거나 업데이트가 실패해서 되돌아갔다면 할 일이 없습니다."), "{}", alert.todo);
    let alert = ChatAlert::of_alert(&mail(MailLang::En), None, Reach::Anywhere);
    assert_eq!((alert.title.as_str(), alert.lead.as_str()), ("FDAI was returned to an older version", "It went from version 0.7.24 to 0.7.18."));
}

#[test]
fn another_installation_says_who_can_confirm_it() {
    let mail = |lang| AlertMail {
        lang,
        kind: "fdai_other_installation",
        source: "azure_log_observer",
        title: "Another FDAI is being installed in this subscription",
        summary: "Nobody confirmed that the organization installs it [actor=a@example.com; installation=0123456789abcdef01234567; confirmed=no; roles=AcrPull:3; acts=]",
        resource_id: "/subscriptions/s/resourcegroups/rg-a",
        ..deletion()
    };
    let alert = ChatAlert::of_alert(&mail(MailLang::Ko), None, Reach::Anywhere);
    assert_eq!(alert.title, "이 구독에 다른 FDAI가 설치되고 있습니다");
    assert!(alert.todo.starts_with("우리가 한 설치면 소유자가 콘솔에서 확인하세요."), "{}", alert.todo);
    assert_eq!(row(&alert.facts, "실행 계정"), Some("a@example.com"));
    let alert = ChatAlert::of_alert(&mail(MailLang::En), None, Reach::Anywhere);
    assert!(alert.todo.contains("an Owner confirms it"), "{}", alert.todo);
}

#[test]
fn acts_that_were_not_reported_are_one_calm_message() {
    let mail = |lang| AlertMail {
        lang,
        kind: "fdai_missed_alerts",
        source: "mandatory_monitoring_observer",
        title: "31 acts of the last days that an earlier version of FDAI did not report",
        summary: "The Activity Log was read once more after the update [missed=31; from_ms=1; to_ms=2; checks=al-25:31; items=al-25|1|a@example.com|/subscriptions/s/x]",
        resource_id: "/subscriptions/s",
        ..deletion()
    };
    let alert = ChatAlert::of_alert(&mail(MailLang::Ko), Some("shop"), Reach::Anywhere);
    assert_eq!(alert.title, "이전 버전의 FDAI가 알리지 못한 작업 31건");
    assert!(alert.lead.ends_with("이미 알린 작업은 뺐습니다.") && alert.todo.starts_with("콘솔에서 이 알림을 열어"), "{} {}", alert.lead, alert.todo);
    assert_eq!(row(&alert.facts, "구독"), Some("shop"));
    assert_eq!(row(&alert.facts, "실행 계정"), None);
    let alert = ChatAlert::of_alert(&mail(MailLang::En), None, Reach::Anywhere);
    assert_eq!(alert.title, "31 acts that an earlier version of FDAI did not report");
}

#[test]
fn checks_and_acts_are_named_the_same_in_chat_mail_and_digest() {
    let listed = AlertMail {
        kind: "fdai.mon.ex-03",
        severity: "critical",
        title: "[shadow] Correlated high-risk key enumeration (prior_rbac=true, two_hop=true, new_ip=false, count_10m=2)",
        summary: "상관 List key 조회 이상 탐지 (직전역할할당=true, 2-hop=true). [actor=ops@example.com; op=Microsoft.Storage/storageAccounts/listKeys/action]",
        rule: Some("rotate_keys_and_review_access"),
        ..deletion()
    };
    let act = AlertMail {
        kind: "activity_threat_hit",
        source: "azure_log_observer",
        title: "Activity Threat MITRE-CLOUD-NET-009: Virtual Network Peering or Transit Route Created or Changed",
        summary: "Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write on scope-0123/resource-group/rg-a/providers/microsoft.network/virtualnetworks/vnet-a",
        resource_id: "scope-0123/resource-group/rg-a/providers/microsoft.network/virtualnetworks/vnet-a",
        rule: None,
        ..deletion()
    };
    for (alert, ko, en) in [
        (listed, "스토리지 계정 키 또는 SAS 조회", "Storage account key or SAS listed"),
        (act, "가상 네트워크 피어링 추가 또는 변경", "Virtual network peering added or changed"),
    ] {
        for (lang, title) in [(MailLang::Ko, ko), (MailLang::En, en)] {
            let alert = AlertMail { lang, ..alert };
            let chat = ChatAlert::of_alert(&alert, None, Reach::Anywhere);
            assert_eq!(chat.title, title);
            let mail = crate::alert_mail::render_alert_mail(&alert);
            assert!(mail.subject.contains(title), "{}", mail.subject);
            assert!(mail.text.contains(&chat.lead) && mail.text.contains(&chat.todo), "{}", mail.text);
            for code in ["[shadow]", "=true", "MITRE", "rotate_keys"] {
                assert!(!mail.text.contains(code) && !chat.lead.contains(code), "{code}: {}", mail.text);
            }
        }
    }
}
