# Console Account Menu implementation ledger

This ledger tracks delivery of
[Console Account Menu](../../roadmap/interfaces/console-account-menu.md).

## Implementation status

### Implementation scope

| Area | State | Evidence | Notes |
|------|-------|----------|-------|
| Identity projection | implemented | `console_rs/src/access_gate.rs`; `crates/adapters/fdai-http-runtime/src/auth.rs`; focused `access_gate` and `auth` tests | Display fields come only from a verified token or the local Azure CLI user. Role decisions are unchanged. |
| Header button and panel | implemented | `console_rs/assets/js/shell/01b-account-menu.js`; `console_rs/tests/account_menu_browser.check.cjs` | Checked with a fixture identity API in Korean and English, light and dark, at five viewport sizes. |
| Sign-out and account switching | in-progress | `console_rs/src/access_gate.rs`; browser check of link targets | The links use platform endpoints that a local Console does not have. No deployed sign-out has been observed. |
| Organization name | not-started | Design only | Needs approval and one live check with the Console managed identity. |
| Profile photo and deployment change | not-started | Design only | Needs approval and administrator consent for `ProfilePhoto.Read.All`. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-12-25 | implemented | Added the account button and panel to the Rust Console header, display fields on `GET /api/v1/auth/self`, and the design for the organization name and profile photo. | `current change`; focused Rust identity tests; `node console_rs/tests/account_menu_browser.check.cjs`; `node console_rs/tests/notification_header.browser.check.cjs` | Deployed sign-out and account switching, organization name, profile photo, and the deployment flag. |

### Remaining work

- [ ] On a deployed Console, **Sign out** ends the session and **Sign in with another account** opens the Microsoft account choice.
- [ ] `GET /tenants` with the Console managed identity returns the tenant display name, or option B is selected with the reason recorded.
- [ ] The photo and organization adapters pass fixture tests for success, no photo, timeout, oversized, and wrong-type responses while staying off by default.
- [ ] The deployment flag creates or hands off the `ProfilePhoto.Read.All` assignment, and an update keeps both settings.
