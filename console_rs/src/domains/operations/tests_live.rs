//! Tests of the live monitoring response and its stream.

use super::*;

#[test]
fn live_incidents_come_from_the_database_when_the_service_misses_them() {
    let recorded = json!({
        "measurement_status": "measured",
        "incidents": [
            {"correlation_id": "known", "resource": "scope-aaaa/x/y"},
            {"correlation_id": "missed", "state": "open"}
        ]
    });

    let mut partial = Map::new();
    partial.insert("incidents".to_string(), json!({"items": [{"correlation_id": "known"}]}));
    merge_db_live_fields(&mut partial, &recorded);
    let items = partial["incidents"]["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["resource"], "scope-aaaa/x/y");
    assert_eq!(items[1]["correlation_id"], "missed");

    let mut unanswered = Map::new();
    unanswered.insert("incidents".to_string(), Value::Null);
    merge_db_live_fields(&mut unanswered, &recorded);
    assert_eq!(unanswered["incidents"], recorded["incidents"]);
}

#[test]
fn a_live_stream_announces_its_planned_end() {
    assert_eq!(live_stream_event_kind(0), Some("snapshot"));
    assert_eq!(live_stream_event_kind(1), Some("tick"));
    assert_eq!(live_stream_event_kind(MAX_LIVE_SSE_TICKS - 1), Some("tick"));
    assert_eq!(live_stream_event_kind(MAX_LIVE_SSE_TICKS), Some("rotate"));
    assert_eq!(live_stream_event_kind(MAX_LIVE_SSE_TICKS + 1), None);
}
