# Console First Discovery implementation ledger

This ledger tracks delivery of
[Console First Discovery](../../roadmap/interfaces/console-first-discovery.md).

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Progress state in Core | implemented | `services_rs/core-control-plane/src/azure_inventory_observer/discovery_progress.rs`; focused `discovery_progress` tests, one with PostgreSQL | In memory of one Core process. |
| Rule check after the relations | implemented | `services_rs/core-control-plane/src/pantheon_control_loop/part1_pantheonagent.rs`; focused `discovery_progress` tests; local run against Azure | Only the first discovery asks for this extra check. |
| Console endpoints | implemented | `console_rs/src/domains/settings/part12_first_discovery.rs` and its tests | Pass on the answer of Core. |
| Console screen | implemented | `console_rs/assets/js/shell/01c-first-discovery.js`; `console_rs/tests/first_discovery_browser.check.cjs` | Checked with 54 fixture subscriptions in Korean and English, light and dark, at three viewport sizes. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-12-26 | implemented | Added the progress state, the two Console endpoints, and the screen. | `current change`; focused Core and Console tests; browser check; a local first discovery of 2 subscriptions, 391 resources, and 1,561 relations that finished in 26 seconds | A deployed installation, a real environment with 50 or more subscriptions, and a real subscription without permission. |
| 2026-12-31 | implemented | The screen names the blocked addresses and the firewall request instead of an internal code, and Core tests the sign-in addresses of its region. | `current change`; focused contract tests; `first_discovery_browser.check.cjs` in Korean and English | Seen with a real firewall on a deployed installation. |

### Remaining work

- [ ] On a newly deployed installation, the screen opens at the first sign-in and reaches the result.
- [ ] In an environment with 50 or more subscriptions, the time left stays close to the real time.
- [ ] A real subscription without the Reader role joins the discovery after the role is granted.
