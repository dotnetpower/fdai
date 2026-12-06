
use super::{chat_scope_query_value, extract_query_keywords, is_resource_group_prompt};

#[test]
fn resource_group_scope_prefix_is_not_a_postgres_search_keyword() {
    for scope in ["rg-example", "rg:rg-example", " RG:rg-example "] {
        assert_eq!(chat_scope_query_value(scope), "rg-example");
        assert_eq!(extract_query_keywords("", scope), vec!["rg-example"]);
    }
}

#[test]
fn sentinel_scope_values_are_not_extracted_as_postgres_keywords() {
    for scope in ["active-scope", "all", "global", "command-deck-chat", ""] {
        assert!(
            extract_query_keywords("리소스그룹 목록", scope).is_empty(),
            "sentinel scope {scope:?} must not become a SQL keyword"
        );
    }
}

#[test]
fn resource_group_prompt_classifier_matches_korean_and_english_queries() {
    for positive in [
        "리소스그룹 목록",
        "리소스 그룹 목록 알려줘",
        "FDAI 리소스그룹 몇 개야?",
        "list resource groups",
        "Show all resource-group inventory",
        "RG 목록 보여줘",
    ] {
        assert!(
            is_resource_group_prompt(positive),
            "expected resource group prompt: {positive}"
        );
    }
    for negative in [
        "현재 인시던트 요약해 줘",
        "merge conflict 해결 방법",
        "target cluster cpu usage",
        "안녕",
    ] {
        assert!(
            !is_resource_group_prompt(negative),
            "unexpected resource group prompt match: {negative}"
        );
    }
}

#[test]
fn other_scope_identifiers_are_preserved() {
    for scope in [
        "subscription-example",
        "/subscriptions/example/resourceGroups/rg-example",
        "구독",
    ] {
        assert_eq!(chat_scope_query_value(scope), scope);
    }
    assert_eq!(chat_scope_query_value("RG: "), "");
}
