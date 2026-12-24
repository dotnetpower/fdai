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
| Organization name | in-progress | `console_rs/src/account_profile.rs`; fixture tests; account menu browser check | On by default in the installer, with the name recorded at installation. A local Console showed the name with an Azure CLI user. No deployed Console has been observed. |
| Profile photo | in-progress | `console_rs/src/account_profile.rs`; fixture tests; account menu browser check | Off by default. Needs administrator consent for `ProfilePhoto.Read.All`; no Graph call has been observed. |
| Deployment flags and update check | in-progress | `scripts/deployment/azure/lib/az-common.sh`; `scripts/deployment/azure/tests/test-account-photo-access.sh`; `scripts/deployment/azure/tests/test-update-console-azure.sh` | Checked with a mocked Azure CLI on both runtimes' wiring. No deployment has used the flags. |

### Implementation history

| Date | State | Change | Evidence | Remaining |
|------|-------|--------|----------|-----------|
| 2026-12-25 | implemented | Added the account button and panel to the Rust Console header, display fields on `GET /api/v1/auth/self`, and the design for the organization name and profile photo. | `current change`; focused Rust identity tests; `node console_rs/tests/account_menu_browser.check.cjs`; `node console_rs/tests/notification_header.browser.check.cjs` | Deployed sign-out and account switching, organization name, profile photo, and the deployment flag. |
| 2026-12-25 | in-progress | Added the organization name and profile photo lookups, both off by default, the two installer flags, and the update plan check. | `current change`; `cargo test -p fdai-console-v1 --lib account_profile`; `scripts/deployment/azure/tests/run-all.sh`; `node console_rs/tests/account_menu_browser.check.cjs` | Live checks on a deployed Console. |
| 2026-12-25 | in-progress | Turned on the organization name by default for Container Apps and AKS. The installer records the name, so the menu does not depend on the managed identity answer. | `current change`; `cargo test -p fdai-console-v1 --lib account_profile`; `scripts/deployment/azure/tests/run-all.sh` | Live checks on one Container Apps and one AKS installation. |

### Remaining work

- [ ] On a deployed Console, **Sign out** ends the session and **Sign in with another account** opens the Microsoft account choice.
- [x] The organization name does not depend on the managed identity answer of `GET /tenants`; mocked script tests cover both runtimes.
- [ ] On one deployed Container Apps Console and one deployed AKS Console, the menu shows the organization name.
- [x] The photo and organization adapters pass fixture tests for success, no photo, timeout, oversized, and wrong-type responses while staying off by default.
- [x] The deployment flags create the `ProfilePhoto.Read.All` assignment or print the administrator command, and an update keeps both settings, in mocked script tests.
- [ ] On a deployed Console with the permission granted, the menu shows the signed-in user's own photo.
