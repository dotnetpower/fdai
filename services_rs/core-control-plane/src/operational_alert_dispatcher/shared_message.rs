// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts with a record of their own that go out together in one message.

use super::{
    admit_alert, current_unix_secs, ledger, remember_recent, send_alert, store_alert, AlertDeltaDecision,
    OperationalAlertEvent,
};
use fdai_http_runtime::pg_adapter::PgWireClient;

/// Stores one alert of several that share a message. The first value says whether people still have to
/// get it, because an earlier try may have sent the message without storing the alert.
pub(crate) async fn record_security_alert(
    client: &mut PgWireClient,
    event: &OperationalAlertEvent,
    part: &str,
) -> (bool, Result<(), &'static str>) {
    let (alert_id, decision) = admit_alert(event, Some(part), current_unix_secs());
    let stored = store_alert(Some(client), &alert_id, event).await;
    let is_untold = decision != AlertDeltaDecision::SuppressCooldown;
    if is_untold {
        remember_recent(alert_id, event.clone(), decision, false);
    }
    (is_untold, stored)
}

/// Sends the message about alerts from `record_security_alert`. What cannot be sent now is queued.
pub(crate) async fn send_security_alert(client: &mut PgWireClient, alert_id: &str, event: &OperationalAlertEvent) {
    if send_alert(Some(client), alert_id, event, true, current_unix_secs()).await {
        if let Ok(mut guard) = ledger().lock() {
            if let Some(record) = guard.recent.iter_mut().rev().find(|record| record.alert_id == alert_id) {
                record.webhook_dispatched = true;
            }
        }
    }
}
