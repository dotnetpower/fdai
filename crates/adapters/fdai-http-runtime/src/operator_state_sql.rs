//! SQL predicates that the Core and the Console share, so one incident or approval request never
//! has two states on two screens.

/// Predicate for a human-approval request (`state_kv kv`, key `hil_park:*`) that a person can still
/// decide: its status is not terminal, its approval window has not passed, and no Console decision
/// is recorded. Every pending count and list MUST use it, so an expired request is never shown as
/// waiting on one screen and as closed on another.
#[macro_export]
macro_rules! hil_park_pending_predicate_sql {
    () => {
        "kv.key LIKE 'hil_park:%' \
         AND COALESCE(lower(kv.value->>'status'), 'pending') NOT IN ('approved', 'approve', 'approved_ready_to_execute', 'rejected', 'reject', 'expired', 'resolved', 'completed', 'cancelled', 'closed') \
         AND CASE \
           WHEN COALESCE(kv.value->'approval_context'->>'expires_at', '') ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T' \
           THEN (kv.value->'approval_context'->>'expires_at')::timestamptz > NOW() \
           ELSE TRUE \
         END \
         AND NOT EXISTS ( \
           SELECT 1 FROM state_kv dec \
           WHERE dec.key = 'console_v1:operations:hil_decision:' || COALESCE(NULLIF(kv.value->>'approval_id', ''), substring(kv.key from 10)) \
         )"
    };
}

/// State of a row of `operator_incident_projection` as an operator sees it: the state that a person
/// recorded on the incident screen, unless the incident was opened or moved again after that.
/// Every list and count MUST use it, so one incident is not open on one screen and resolved on
/// another.
#[macro_export]
macro_rules! incident_state_sql {
    () => {
        "COALESCE((SELECT iv.value->>'target_status' FROM state_kv iv \
         WHERE iv.key LIKE 'console\\_v1:operations:intervention:%' \
         AND iv.value->>'correlation_id' IN (correlation_id, canonical_incident_id, canonical_incident_number) \
         AND COALESCE(iv.value->>'target_status', '') <> '' \
         AND iv.updated_at >= COALESCE((SELECT max((h->>'created_at')::timestamptz) \
         FROM jsonb_array_elements(history) h WHERE h->>'action_kind' LIKE 'incident.%' \
         AND h->>'created_at' ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T'), '-infinity') \
         ORDER BY iv.updated_at DESC LIMIT 1), projected_state)"
    };
}
