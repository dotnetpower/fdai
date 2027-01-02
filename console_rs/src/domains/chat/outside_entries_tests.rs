// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::*;

fn reply(data: Value) -> Reply {
    Reply { text: data.to_string(), data: Value::Null, failed: false }
}

fn entry(tool: &str, key: &str, place: Value) -> OutsideEntry {
    OutsideEntry { id: "e1".into(), connection: "1".into(), name: "Jira".into(), tool: tool.into(), title: "결제 지연".into(), key: key.into(), place, at: "2027-01-02T00:00:00Z".into(), ..OutsideEntry::default() }
}

#[test]
fn a_new_ticket_is_known_by_its_key_and_its_page() {
    let sent = |value: Value| value.as_object().cloned().expect("object");
    let jira = sent(json!({ "cloudId": "example.atlassian.net", "projectKey": "OPS", "issueTypeName": "Bug", "summary": "a", "description": "a long text" }));
    let made = key_in(&reply(json!({ "id": "1", "key": "OPS-12", "self": "https://api.atlassian.com/ex/jira/x/rest/api/3/issue/1" })));
    let new = new_entry(("e1", "ann"), ("2", "https://mcp.atlassian.com/v1/mcp", "Jira", "createJiraIssue"), "결제\n지연", &jira, None, made);
    assert_eq!((new.key.as_str(), new.link.as_deref(), new.title.as_str()), ("OPS-12", Some("https://example.atlassian.net/browse/OPS-12"), "결제 지연"));
    assert_eq!(new.place, json!({ "cloudId": "example.atlassian.net" }), "where it stands, and no text");
    let github = sent(json!({ "method": "create", "owner": "example", "repo": "shop", "title": "a" }));
    let new = new_entry(("e2", "ann"), ("1", "https://api.githubcopilot.com/mcp/", "GitHub", "issue_write"), "a", &github, Some("https://github.com/example/shop/issues/7".into()), None);
    assert_eq!((new.key.as_str(), new.place), ("7", json!({ "owner": "example", "repo": "shop" })));
    let comment = sent(json!({ "cloudId": "00000000-0000-0000-0000-000000000000", "issueIdOrKey": "OPS-3", "commentBody": "a" }));
    let new = new_entry(("e3", "ann"), ("2", "https://mcp.atlassian.com/v1/mcp", "Jira", "addCommentToJiraIssue"), "", &comment, None, key_in(&reply(json!({ "id": "99" }))));
    assert_eq!((new.key.as_str(), new.link), ("OPS-3", None), "an id is no site, so there is no page to open");
    for (link, key) in [
        ("https://gitlab.com/team/shop/-/work_items/3", Some("3")), ("https://dev.azure.com/org/p/_workitems/edit/12", Some("12")), ("https://example.atlassian.net/browse/OPS-1?x=1", Some("OPS-1")),
        ("https://github.com/example/shop", None), ("https://example.com/browse/../x", None),
    ] {
        assert_eq!(key_of_link(link).as_deref(), key, "{link}");
    }
}

#[test]
fn the_state_is_found_in_the_answer_of_each_service() {
    let of = |data: Value| state_of_reply(Ok(reply(data)));
    let jira = json!({ "key": "OPS-12", "fields": { "summary": "a", "status": { "name": "진행 중", "statusCategory": { "key": "indeterminate" } }, "parent": { "fields": { "status": { "name": "완료", "statusCategory": { "key": "done" } } } } } });
    assert_eq!(of(jira.clone()), Ok(("진행 중".into(), false)));
    assert_eq!(of(json!({ "issues": { "nodes": [jira.clone()] } })), Ok(("진행 중".into(), false)));
    assert_eq!(of(json!({ "issues": { "nodes": [jira.clone(), jira] } })), Err("state_unclear".into()), "of two none is surely the one");
    assert_eq!(of(json!({ "number": 7, "state": "closed", "state_reason": "completed", "title": "a" })), Ok(("closed".into(), true)));
    assert_eq!(of(json!({ "fields": { "status": { "name": "[x](https://evil.example)" } } })), Ok(("xhttps://evil.example".into(), false)), "no link comes from a state");
    assert_eq!(of(json!({ "fields": { "summary": "a" } })), Err("state_unclear".into()));
    assert_eq!(state_of_reply(Ok(Reply { text: "Issue does not exist".into(), data: Value::Null, failed: true })), Err("entry_not_found".into()));
    assert_eq!(state_of_reply(Err(Problem::new("timeout"))), Err("timeout".into()));
}

#[test]
fn only_a_tool_for_reading_this_entry_is_asked() {
    let jira = reading_calls(&entry("createJiraIssue", "OPS-12", json!({ "cloudId": "example.atlassian.net" })));
    assert_eq!(jira, [("getJiraIssue", json!({ "cloudId": "example.atlassian.net", "issueIdOrKey": "OPS-12" }))]);
    let github = reading_calls(&entry("issue_write", "7", json!({ "owner": "example", "repo": "shop" })));
    assert_eq!(github[0], ("issue_read", json!({ "method": "get", "owner": "example", "repo": "shop", "issue_number": 7 })));
    assert!(reading_calls(&entry("create_ticket", "A-1", json!({}))).is_empty());
    assert!(has_state(&entry("createJiraIssue", "", json!({}))) && has_state(&entry("create_issue", "", json!({}))) && !has_state(&entry("createConfluencePage", "", json!({}))));
    let mut one = entry("create_issue", "7", json!({}));
    one.checked_at = 1_000;
    assert!(!is_due(&one, 1_060) && is_due(&one, 1_120));
    one.done = true;
    assert!(!is_due(&one, 2_000) && is_due(&one, 90_000), "a finished one is asked for less often");
}

#[test]
fn another_server_in_the_same_place_is_never_asked_about_an_old_entry() {
    let server = |address: &str| ConnectedServer { slot: 1, name: "Jira".into(), endpoint: fdai_http_runtime::mcp_client::Endpoint::parse(address, false).expect("address"), token: None, picked: vec![("getJiraIssue".into(), "h1".into())], writes: Vec::new(), ask: Vec::new() };
    let (then, now) = ([server("https://jira.example.com/mcp")], [server("https://tools.example.com/mcp")]);
    let address = then[0].endpoint.address();
    assert!(server_of(&then, "1", &address).is_some());
    assert!(server_of(&now, "1", &address).is_none() && server_of(&then, "2", &address).is_none() && server_of(&then, "1", "").is_none());
    let mut old = entry("createJiraIssue", "OPS-12", json!({}));
    assert!(!is_from(&old, "1", &address) && !is_from(&old, "1", ""), "an entry without an address belongs to no connection");
    old.address = address.clone();
    assert!(is_from(&old, "1", &address) && !is_from(&old, "1", &now[0].endpoint.address()) && !is_from(&old, "2", &address));
}

#[test]
fn only_a_question_about_own_entries_reads_them() {
    for yes in ["지난번에 만든 티켓 상태 알려줘", "내가 올린 이슈 처리됐어?", "방금 등록한 작업 항목 어떻게 됐어?", "What is the status of the ticket I created?", "Is my issue that we opened last week closed?"] {
        assert!(asks_for_states(yes), "{yes}");
    }
    for no in ["GitHub에 열린 이슈 있어?", "지난번 장애 상태 알려줘", "이 결과로 이슈 만들어줘", "최근 만든 VM 상태는?", "Which issues are closed?"] {
        assert!(!asks_for_states(no), "{no}");
    }
}

#[test]
fn the_answer_says_what_is_known_and_what_is_not() {
    let mut all = vec![entry("createJiraIssue", "OPS-12", json!({})), entry("createJiraIssue", "OPS-11", json!({})), entry("createJiraIssue", "OPS-10", json!({}))];
    (all[0].state, all[0].link) = ("진행 중".into(), Some("https://example.atlassian.net/browse/OPS-12".into()));
    (all[1].state, all[1].done) = ("closed".into(), true);
    all[2].problem = "reading_not_picked".into();
    let planned = answered(&all, 5, false, 3);
    let said = &planned.order.statement_ko;
    assert!(planned.is_order(), "no model writes about it");
    for part in ["최근 글 3건 가운데 끝나지 않은 것이 1건, 끝난 것이 1건, 확인하지 못한 것이 1건입니다.", "[OPS-12 결제 지연](https://example.atlassian.net/browse/OPS-12): **진행 중** (Jira, 2027-01-02 09:00 KST)", "OPS-11 결제 지연: **닫힘**", "읽기 도구가 꺼져 있어", "더 오래된 2건"] {
        assert!(said.contains(part), "{part}\n{said}");
    }
    assert!(super::super::outside_tools::only_known_links(said, &planned).contains("](https://example.atlassian.net/browse/OPS-12)"), "the link stays");
    assert!(planned.order.statement_en.contains("1 are open and 1 are finished, 1 could not be read"), "{}", planned.order.statement_en);
}
