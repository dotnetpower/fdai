//! Completes the record of an alert that was already sent, without another message.

use super::*;

/// Replaces the text of the alert that `first` raised for `actor` with the text of `whole`. What people did
/// with the alert stays, and so does the time at which it was found.
pub(crate) async fn amend_security_alert(
    client: &mut PgWireClient,
    first: &OperationalAlertEvent,
    actor: &str,
    whole: &OperationalAlertEvent,
) -> Result<(), &'static str> {
    let id = sha256_hex(&alert_dedup_key(first, Some(actor)))[..16].to_string();
    let sql = format!(
        "UPDATE state_kv SET value = value || jsonb_build_object('observation', {}::text) WHERE key = {};",
        pg_quote_literal(&whole.summary),
        pg_quote_literal(&format!("runtime:operational-alert:{id}")),
    );
    execute_alert_pg_sql(Some(client), &sql).await
}
