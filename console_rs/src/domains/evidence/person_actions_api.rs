// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `GET /api/v1/evidence/person-actions`: what people did in this Console. See
//! [`crate::repos::evidence::person_actions`].

use super::{
    bad_request_response, find_query, json, json_api_response, parse_query_pairs, validate_enum_param,
    validate_search_query, AppState, HeaderMap, Response, State, StatusCode, Uri, SCHEMA_VERSION,
};
use crate::repos::evidence::person_actions::{fetch_person_actions, parse_cursor, Asked, AREAS, MOST_ROWS};

const WINDOWS: [&str; 5] = ["24h", "7d", "30d", "90d", "all"];
const ROWS: usize = 50;

fn asked(pairs: &[(String, String)]) -> Result<Asked, &'static str> {
    let given = |key| find_query(pairs, key).map(str::trim).filter(|v| !v.is_empty());
    let person = given("person").unwrap_or_default();
    if person.len() > 2_000 || person.chars().any(char::is_control) {
        return Err("invalid_person");
    }
    Ok(Asked {
        hours: match given("window") {
            Some("24h") => Some(24),
            Some("7d") => Some(7 * 24),
            Some("30d") => Some(30 * 24),
            Some("90d") => Some(90 * 24),
            _ => None,
        },
        area: given("area").filter(|v| *v != "all").unwrap_or_default().to_ascii_lowercase(),
        person: person.to_string(),
        alert_kinds: Vec::new(),
        q: given("q").unwrap_or_default().to_string(),
        accounts: Vec::new(),
        before: match given("before") {
            None => None,
            Some(raw) => Some(parse_cursor(raw).ok_or("invalid_before")?),
        },
        limit: match given("limit") {
            None => ROWS,
            Some(raw) => raw.parse().ok().filter(|n| (1..=MOST_ROWS).contains(n)).ok_or("invalid_limit")?,
        },
        each: given("each") == Some("1"),
    })
}

pub(super) async fn api_evidence_person_actions(State(state): State<AppState>, headers: HeaderMap, uri: Uri) -> Response {
    let pairs = parse_query_pairs(uri.query());
    let areas: Vec<&str> = std::iter::once("all").chain(AREAS).collect();
    let checked = validate_enum_param(&pairs, "window", &WINDOWS)
        .and_then(|()| validate_enum_param(&pairs, "area", &areas))
        .and_then(|()| validate_search_query(&pairs, "q"));
    if let Err(err) = checked {
        return err.into_response();
    }
    let mut asked = match asked(&pairs) {
        Ok(asked) => asked,
        Err(code) => return bad_request_response(code, "The value of a filter cannot be read."),
    };
    let read = if state.db.is_configured() {
        if !asked.q.is_empty() {
            asked.accounts = crate::people_names::accounts_named(&state, &headers, &asked.q).await;
        }
        fetch_person_actions(&state.db, &asked).await
    } else {
        Err(String::from("database_not_configured"))
    };
    let (measured, reason, data) = match read {
        Ok(data) => ("measured", serde_json::Value::Null, data),
        Err(err) => {
            // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
            eprintln!("fdai-console-v1: the records of what people did could not be read: {}", err.escape_debug());
            ("not-measured", json!("database_unavailable"), serde_json::Value::Null)
        }
    };
    json_api_response(
        StatusCode::OK,
        json!({
            "schema_version": SCHEMA_VERSION, "source": "postgres-direct", "domain": "evidence", "panel": "audit",
            "measurement_state": measured, "measurement_status": measured, "read_only": true, "reason": reason, "data": data,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(query: &str) -> Result<Asked, &'static str> {
        asked(&parse_query_pairs(Some(query)))
    }

    #[test]
    fn a_question_is_read_and_a_broken_one_is_refused() {
        let good = of("window=7d&area=alerts&person=kim%40example.com&limit=500&each=1&before=1767000000000~0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!((good.hours, good.area.as_str(), good.person.as_str(), good.limit, good.each), (Some(168), "alerts", "kim@example.com", 500, true));
        assert_eq!(good.before.unwrap().0, 1_767_000_000_000);
        let plain = of("area=all").unwrap();
        assert_eq!((plain.hours, plain.area.as_str(), plain.limit), (None, "", ROWS));
        for bad in ["limit=0", "limit=501", "limit=x", "before=1", "before=1~x' OR true"] {
            assert!(of(bad).is_err(), "{bad}");
        }
    }
}
