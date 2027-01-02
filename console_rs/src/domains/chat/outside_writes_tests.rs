// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_http_runtime::mcp_client::Endpoint;

fn tool(name: &str, input: Value) -> Tool {
    Tool { name: name.into(), title: String::new(), description: String::new(), read_only: false, destructive: false, unsaid: false, suspicious: false, hash: "h1".into(), input }
}

fn github_issue() -> Tool {
    tool("issue_write", json!({
        "type": "object", "required": ["method", "owner", "repo"],
        "properties": {
            "method": { "type": "string", "enum": ["create", "update"] }, "owner": { "type": "string" }, "repo": { "type": "string" },
            "title": { "type": "string" }, "body": { "type": "string" }, "issue_number": { "type": "number" },
            "labels": { "type": "array", "items": { "type": "string" } }, "assignees": { "type": "array", "items": { "type": "string" } },
            "extra": { "type": "object" },
        },
    }))
}

fn server() -> ConnectedServer {
    ConnectedServer {
        slot: 1, name: "GitHub".into(), endpoint: Endpoint::parse("https://api.githubcopilot.com/mcp/x/issues", false).unwrap(), token: None,
        picked: Vec::new(), writes: vec![("issue_write".into(), "h1".into())], ask: Vec::new(),
    }
}

#[test]
fn the_form_holds_the_answer_and_where_it_went_last_time() {
    let tool = github_issue();
    assert!(is_usable(&tool) && !is_usable(&self::tool("odd", json!({ "required": ["at"], "properties": { "at": { "type": "object" } } }))));
    let draft = Draft { title: "결제가\n왜 느려?", text: "원인은 `db-a`입니다.", at: "2027-01-02 09:00 KST" };
    let form = form_of(&Place::of_server(server(), &tool), &draft, &json!({ "owner": "example", "repo": "shop" }), "req-0001");
    let of = |name: &str| form["fields"].as_array().unwrap().iter().find(|f| f["key"] == format!("arguments.{name}")).cloned().unwrap_or(Value::Null);
    assert_eq!((of("method")["value"].as_str(), of("owner")["value"].as_str(), of("repo")["value"].as_str()), (Some("create"), Some("example"), Some("shop")));
    assert_eq!(of("title")["value"], "결제가 왜 느려?");
    assert_eq!(of("body")["value"], "원인은 `db-a`입니다.\n\n---\nFDAI · 2027-01-02 09:00 KST");
    assert_eq!((&of("body")["type"], &of("issue_number")["more"], &of("labels")["more"]), (&json!("textarea"), &json!(true), &json!(false)));
    assert!(of("extra").is_null(), "an input that a form cannot hold is left out");
    assert_eq!(form["fields"][3]["key"], "arguments.title", "what is required comes before the texts");
}

#[test]
fn the_values_of_the_form_become_what_the_tool_wants() {
    let tool = github_issue();
    let base = json!({ "method": "create", "owner": "example", "repo": "shop", "title": " A ", "body": "one\r\ntwo", "labels": "bug, slow,", "issue_number": "7", "assignees": "" });
    let sent = arguments_of(&tool, &base).unwrap();
    assert_eq!(Value::Object(sent.clone()), json!({ "method": "create", "owner": "example", "repo": "shop", "title": "A", "body": "one\ntwo", "labels": ["bug", "slow"], "issue_number": 7 }));
    assert_eq!(worth_keeping(&tool, &sent), json!({ "method": "create", "owner": "example", "repo": "shop" }), "no text and no number of an issue");

    let with = |name: &str, value: Value| {
        let mut next = base.clone();
        next[name] = value;
        arguments_of(&tool, &next).unwrap_err()
    };
    assert_eq!(with("repo", json!("")), ("input_missing", "repo".into()));
    assert_eq!(with("method", json!("delete")), ("invalid_input", "method".into()));
    assert_eq!(with("issue_number", json!("seven")), ("invalid_input", "issue_number".into()));
    assert_eq!(with("extra", json!("x")).0, "unknown_input");
    assert_eq!(with("owner", json!({ "a": 1 })).0, "invalid_input");
    assert_eq!(with("body", json!("password: hunter2-hunter2")), ("holds_a_secret", "body".into()));
    let mut mail = base.clone();
    mail["body"] = json!("ask person@example.com, the key was [REDACTED]");
    assert!(arguments_of(&tool, &mail).is_ok());
}

#[test]
fn only_an_order_without_a_question_gets_the_form_at_once() {
    for yes in ["이 결과로 GitHub 이슈 만들어줘", "방금 답변을 Jira 티켓으로 등록해줘", "Create an issue in GitHub from this", "please open a ticket in Jira"] {
        assert!(asks_to_post(yes), "{yes}");
    }
    for no in ["GitHub에 열린 이슈 있어?", "결제 지연 원인을 찾아서 GitHub 이슈 만들어줘", "이슈는 어떻게 만들어줘야 해?", "issue가 만들어진 날은?", "How do I open a ticket?", "VM 하나 만들어줘"] {
        assert!(!asks_to_post(no), "{no}");
    }
    let (create, comment, page) = (tool("createJiraIssue", json!({})), tool("addCommentToJiraIssue", json!({})), tool("createConfluencePage", json!({})));
    let all = [&comment, &page, &create];
    let chosen = |question: &str| fitting(&all, question).unwrap().name.clone();
    assert_eq!((chosen("Jira 티켓 만들어줘"), chosen("댓글 남겨줘"), chosen("Confluence 페이지로 올려줘")), (create.name.clone(), comment.name.clone(), page.name.clone()));
}

#[test]
fn a_call_that_may_have_arrived_is_never_called_lost() {
    let reply = |text: &str, failed: bool| Ok((Listing::default(), vec![Ok(Reply { text: text.into(), data: Value::Null, failed })]));
    let problem = |code: &str| Ok((Listing::default(), vec![Err(Problem::new(code))]));
    assert_eq!(outcome_of(problem("timeout")), Outcome::Unknown);
    assert_eq!(outcome_of(problem("cut_off")), Outcome::Unknown);
    assert_eq!(outcome_of(Err(Problem::new("timeout"))), Outcome::Unknown);
    assert_eq!(outcome_of(Err(Problem::new("cut_off"))), Outcome::NotSent("cut_off".into()), "the opening failed, so the call never left");
    assert_eq!(outcome_of(problem("not_allowed")), Outcome::NotSent("not_allowed".into()));
    assert_eq!(outcome_of(reply("no such repository", true)), Outcome::Refused("no such repository".into()));
    let posted = |text: &str| match outcome_of(reply(text, false)) {
        Outcome::Posted { link, .. } => link,
        other => panic!("{other:?}"),
    };
    assert_eq!(posted(r#"{"id":"1","url":"https://github.com/example/shop/issues/7"}"#).as_deref(), Some("https://github.com/example/shop/issues/7"));
    assert_eq!(posted(r#"{"issue":{"url":"https://api.github.com/x","html_url":"https://github.com/example/shop/issues/8"}}"#).as_deref(), Some("https://github.com/example/shop/issues/8"));
    assert_eq!(posted("Created. See https://example.com/browse/OPS-1.").as_deref(), Some("https://example.com/browse/OPS-1"));
    assert_eq!(posted("see https://user@evil.example/x and javascript:alert(1)"), None);
}

#[test]
fn a_work_item_starts_with_a_kind_that_the_project_has() {
    let input = json!({ "required": ["issueTypeName", "title"], "properties": {
        "issueTypeName": { "type": "string", "enum": ["Task", "Issue"] }, "title": { "type": "string" }, "description": { "type": "string" }, "tags": { "type": "array", "items": { "type": "string" } },
    } });
    let mut made = tool("create_issue", input);
    made.title = "작업 항목 만들기".into();
    let target = issues::Target::for_test("azure-devops", "example/My Project/shop");
    let place = Place { name: target.name(), slot: target.id.clone(), address: target.address(), tool: made, way: Way::Repository(target) };
    let draft = Draft { title: "결제 지연", text: "원인은 `db-a`입니다.", at: "2027-01-02 09:00 KST" };
    let kind = |kept: Value| form_of(&place, &draft, &kept, "req-0001")["fields"][0].clone();
    assert_eq!((&kind(Value::Null)["key"], &kind(Value::Null)["value"]), (&json!("arguments.issueTypeName"), &json!("Issue")));
    assert_eq!(kind(json!({ "issueTypeName": "Task" }))["value"], "Task", "the last choice stays");
    assert_eq!(kind(json!({ "issueTypeName": "Gone" }))["value"], "Issue");
    let form = form_of(&place, &draft, &Value::Null, "req-0001");
    assert_eq!((&form["title_ko"], &form["title_en"]), (&json!("Azure DevOps example/My Project에 올리기: 작업 항목 만들기"), &json!("Post to Azure DevOps example/My Project: create a work item")));
    assert_eq!(form["body"]["tool"], "repo-azure-devops:create_issue");
}

#[test]
fn the_words_choose_one_repository_or_none() {
    let all = || vec![issues::Target::for_test("github", "example/shop"), issues::Target::for_test("github", "example/ops"), issues::Target::for_test("azure-devops", "example/team/web")];
    let chosen = |question: &str| named_repository(all(), question).map(|one| one.name());
    assert_eq!(chosen("shop 저장소에 이슈 만들어줘").as_deref(), Some("GitHub example/shop"));
    assert_eq!(chosen("github 이슈 만들어줘"), None, "two could be meant, and the button below the answer lets the person choose");
    assert_eq!(chosen("이 결과로 작업 항목 만들어줘").as_deref(), Some("Azure DevOps example/team"));
    assert_eq!(chosen("shop에 댓글 달아줘"), None);
}

#[test]
fn an_answer_becomes_html_for_a_service_without_markdown() {
    let html = super::super::answer_delivery::markdown_as_html("## 원인\n\n**db-a** <script>\n\n- 하나\n\n| 이름 | 값 |\n|---|---|\n| a | 1 |");
    assert!(html.contains("<b>db-a</b> &lt;script&gt;") && html.contains("원인</h2>") && html.contains("<td") && !html.contains("<script"), "{html}");
}
