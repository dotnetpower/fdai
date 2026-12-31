# Console Change History implementation ledger

This ledger tracks delivery of
[Console Change History](../../roadmap/interfaces/console-change-history.md).

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Known time of each subscription | implemented | `services_rs/core-control-plane/src/azure_log_observer/history_coverage.rs` and its tests with PostgreSQL | An installation without the record derives it from stored rows. |
| Catching up after a long stop | implemented | `services_rs/core-control-plane/src/azure_log_observer/activity_window.rs`, `services_rs/core-control-plane/src/activity_log_pace.rs`, `services_rs/core-control-plane/src/mandatory_monitoring_observer/late_order_tests.rs` and their tests with PostgreSQL | The required monitoring keeps its own read position, shares the pace, and judges the newest hour first as well. Flow logs, AI and app metrics, and logs above the subscriptions are still read oldest first. |
| Fill in Core | implemented | `services_rs/core-control-plane/src/azure_log_observer/history_fill.rs` and its tests with PostgreSQL | One Core process does the work. |
| Late alerts as one summary | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/delta_changes.rs` and its tests | Covers the time that the running reader catches up by itself. |
| One look back for alerts that an earlier version lost | implemented | `services_rs/core-control-plane/src/mandatory_monitoring_observer/missed_alerts.rs` and its tests with PostgreSQL; `console_rs/tests/own_changes_alert.test.cjs` | Runs once, at the first start of a version that has it. |
| Console endpoints | implemented | `console_rs/src/domains/change_history.rs`, `console_rs/src/repos/change_history.rs` and their tests | |
| Console screen | implemented | `console_rs/templates/operations/scripts/23-change-history.js`; `console_rs/tests/change_history.test.cjs` | |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-12-31 | implemented | Added the known time, the fill, the endpoints, and the screen. | `current change`; focused Core and Console tests; a local fill of seven days of two real subscriptions with 14,303 changes and no duplicate, compared with the Azure CLI for one hour; a fill of 30 days ended for the quiet subscription and was stopped after more than 25 minutes for a subscription with over 10,000 changes on single days | A deployed installation, a real subscription that refuses the read, and an environment with 50 or more subscriptions. |
| 2026-12-31 | implemented | Paced the fill to 30 of the 50 reads that Azure allows in 30 seconds for each subscription, cut the time into parts, and estimated each age by itself. | `current change`; focused Core tests with PostgreSQL, one of them with 60 subscriptions, and Console tests; a local fill of 90 days of two real subscriptions that ended after 68 minutes with 4,476 requests, 173,130 changes without a duplicate, 448 MB, and no refused request, while every cycle of the running reader succeeded | A deployed installation, a real subscription that refuses the read, and a real environment with 50 or more subscriptions. |
| 2026-12-31 | implemented | The running reader takes the last hour first and catches up afterwards, all readers of the Activity Log share one pace, a filled record keeps no value twice, and the screen shows the size of the database before a fill. | `current change`; focused Core and Console tests; a local restart of two real subscriptions after a stop of three days: the newest changes were stored in the first cycle, all 72 hours after 20 minutes in 21 cycles, no refused request, and no missing key among 10,212 of the same time in another installation; a fill of 9,666 changes took 2.2 KB each instead of 2.6 KB | A deployed installation that is off every night, and the required monitoring after a long stop. |
| 2026-12-31 | implemented | After a long stop, the required monitoring judges the newest hour first and works off the missed time. It fixed three ways to lose an alert: a record that one read brought twice counted as judged, a past part that ended early was judged by its end alone, and the list of told acts dropped the newest ones. | `current change`; focused Core tests with PostgreSQL and the tests of the shared rules; a local restart of two real subscriptions after a stop of three days: the newest hour was judged in the first cycle, all 72 hours after about 30 minutes, no refused request, and 30 deletions of key vaults and log stores that the version before had not alerted; what only that version had alerted was the same act in another alert, outside the time that the new run read, or about a resource that was deleted in between | A deployed installation that is off every night. |
| 2026-12-31 | implemented | After an update, the required monitoring reads up to seven days once more, judges only the crowded times, and sends one alert for each subscription about acts that an earlier version did not report. | `current change`; focused Core tests with PostgreSQL, message and Console tests, and the alert in a browser in Korean and English; a local update from an earlier version that had worked off three days of two real subscriptions: the quiet one got no alert, the busy one got one alert after 28 minutes about 79 acts, 66 of them deletions of key vaults and log stores, which agrees with what a complete run finds, no named act had an alert before, and Azure refused no request | An update on a deployed installation. Logs above the subscriptions and flow logs are not read again. |

### Remaining work

- [ ] On a deployed installation, a fill of 30 days ends and goes on after an update of the application.
- [ ] A deployed installation that was off for a night shows the newest changes in its first minutes.
- [x] After a long stop, the required monitoring judges the newest events before the older ones.
- [ ] A deployed installation that was off for a night sends the alerts of the newest hour first and each alert of the night once.
- [ ] A real subscription without the Reader role can be filled after the role is granted.
- [ ] In an environment with 50 or more subscriptions, a fill of 90 days ends without a refused request.
