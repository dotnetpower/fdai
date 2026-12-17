# `fdai-log-win` — On-Premises Windows / AD / Exchange DFIR Log Analyzer

`fdai-log-win` is a standalone, offline, read-only Pure-Rust CLI that analyzes exported Windows Event Logs (`.evtx` / XML / CSV), Active Directory logs, IIS/Exchange logs, and on-premises infrastructure logs to detect traces of security breaches and generate self-contained HTML and Excel (`.xlsx`) forensic reports.

> **Defensive scope:** `fdai-log-win` performs offline, read-only breach and intrusion evidence analysis on operator-supplied log files. It does **not** perform active network scanning, vulnerability exploitation, credential attacks, or system modification.

## Privacy Policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

- `fdai-log-win` runs 100% locally and offline on user-supplied log files.
- No telemetry, crash reports, or log contents are sent to any external server.
- No registry keys, scheduled tasks, services, or system configuration changes are performed.
- Uninstall by deleting the standalone `fdai-log-win.exe` binary.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

### Team roles

- **Committers and reviewers:** [FDAI maintainers (`@dotnetpower`)](https://github.com/dotnetpower)
- **Approvers:** [Repository owner (`@dotnetpower`)](https://github.com/dotnetpower)

All committers, reviewers, and approvers use multi-factor authentication (MFA) on both GitHub and SignPath.io. Every release binary is built automatically from source on GitHub Actions (`windows-latest`) and requires explicit manual approval in SignPath before signing.

### Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

## License

`tools_rs/fdai-log-win` is explicitly excluded from the root repository's
Business Source License 1.1 ([`../../LICENSE`](../../LICENSE)) and is licensed
separately under the **Apache License, Version 2.0** (see [`LICENSE`](LICENSE)).

## SignPath Foundation Onboarding & Release Checklist

### 1. OSI License Scope & Internal Crate Dependency Constraint

SignPath Foundation requires signed projects and their components to use an
[OSI-approved Open Source license](https://opensource.org/licenses) without
commercial dual-licensing or proprietary/non-OSS components.

- **Package carve-out applied:** `tools_rs/fdai-log-win` declares
  `license = "Apache-2.0"` ([`Cargo.toml`](Cargo.toml) and [`LICENSE`](LICENSE))
  and is explicitly excluded from the root repository's **BSL 1.1**
  [`LICENSE`](../../LICENSE).
- **Important build-dependency caveat to verify before SignPath review:**
  [`Cargo.toml`](Cargo.toml) currently links three internal workspace crates
  (`fdai-contracts`, `fdai-domain-core`, and `fdai-xlsx-export`) that remain
  under the root **BSL 1.1** license. Because SignPath Foundation's terms
  prohibit non-OSS components inside signed binaries and review the repository's
  overall licensing:
  1. **To make `fdai-log-win.exe` 100% Apache-2.0 self-contained:** Remove or
     replace the static dependencies on BSL 1.1 workspace crates
     (`fdai-contracts`, `fdai-domain-core`, `fdai-xlsx-export`) so every line
     compiled into `fdai-log-win.exe` is under an OSI-approved license.
  2. **If SignPath Foundation declines due to the root BSL 1.1 monorepo or
     linked BSL 1.1 crates:** Keep this single repository and BSL 1.1 intact,
     and switch only the `sign-fdai-log-win` job in
     `.github/workflows/cli-release.yml` to a commercial/individual CA
     certificate (such as Certum Individual Cloud Code Signing).

### 2. SignPath Artifact Configuration (File Metadata Restrictions)

`tools_rs/fdai-log-win/build.rs` embeds identical Windows PE `VERSIONINFO` metadata on both Linux cross-builds (`x86_64-pc-windows-gnu`) and GitHub Actions native Windows builds (`x86_64-pc-windows-msvc`):

| PE Attribute | Value |
| --- | --- |
| `ProductName` | `FDAI On-Premises Security Log Analyzer` |
| `ProductVersion` | `<CARGO_PKG_VERSION>` (e.g. `0.1.1`) |
| `FileVersion` | `<CARGO_PKG_VERSION>.0` (e.g. `0.1.1.0`) |
| `CompanyName` | `FDAI` |
| `OriginalFilename` | `fdai-log-win.exe` |
| `InternalName` | `fdai-log-win.exe` |

Configure the SignPath Artifact Configuration (`fdai-log-win-exe`) to sign `fdai-log-win.exe` with Authenticode + RFC 3161 timestamping and enforce `ProductName = "FDAI On-Premises Security Log Analyzer"`.

### 3. GitHub Environment & Repository Variable Setup (`signpath-release`)

Create a GitHub Environment named `signpath-release` (with required reviewers / MFA recommended) and configure the following secrets and variables:

| Scope | Type | Name | Example / Notes |
| --- | --- | --- | --- |
| Environment (`signpath-release`) | Secret | `SIGNPATH_API_TOKEN` | SignPath CI user API token |
| Environment (`signpath-release`) | Variable | `SIGNPATH_ORGANIZATION_ID` | SignPath Organization GUID |
| Environment (`signpath-release`) | Variable | `SIGNPATH_PROJECT_SLUG` | `fdai-log-win` (default) |
| Environment (`signpath-release`) | Variable | `SIGNPATH_SIGNING_POLICY_SLUG` | `release-signing` (default) |
| Environment (`signpath-release`) | Variable | `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` | `fdai-log-win-exe` (default) |
| **Repository** (Actions variable) | Variable | `SIGNPATH_ENABLED` | `true` — evaluated in job-level `if:` to auto-sign on `cli-v*` tags (environment-scoped variables are not readable in job-level `if:`) |

### 4. Initial Release, SignPath Application, & Deploying to `hub.msfdai.com`

1. **Initial public release (required before SignPath Foundation review):** Run **Actions → `cli-release`** with `release_tag = cli-v0.1.1`, `publish_github_release = true`, and `sign_with_signpath = false`. This publishes `fdai-log-win-0.1.1-windows-x86_64.exe`/`.zip` and the required `Code signing policy` section on the GitHub Release page.
2. **Apply to SignPath Foundation (`https://signpath.org`):** Submit `https://github.com/dotnetpower/fdai` (referencing `tools_rs/fdai-log-win` Apache-2.0 license, the `cli-v0.1.1` release, and `https://hub.msfdai.com/v1/downloads/fdai-log-win/`).
3. **Run signed releases after approval:** Configure the `signpath-release` environment above and trigger **Actions → `cli-release`** with `sign_with_signpath = true` (or push a `cli-v*` tag once Repository variable `SIGNPATH_ENABLED=true`).
4. Approve the pending signing request in the SignPath web UI (MFA required).
5. The workflow automatically verifies `Get-AuthenticodeSignature` (`Status == Valid` + RFC 3161 timestamp), overlays the signed `fdai-log-win-<version>-windows-x86_64.exe` and `.zip`, recomputes `SHA256SUMS.txt`, and builds `fdai-cli-release-hub-bundle.tar.gz`.
6. Extract `fdai-cli-release-hub-bundle.tar.gz` into `hub.msfdai.com`'s `FDAI_RELEASE_HUB_BIN_DIR` (e.g. `/app/downloads`) so `/v1/downloads/fdai-log-win/` serves the signed Windows executable and updated checksums/manifest.

### 5. Fallback if SignPath Foundation Declines (BSL 1.1 Monorepo / Internal Crate Link)

If SignPath Foundation declines the free OSS application due to the root BSL 1.1 license or the statically linked BSL 1.1 internal crates, keep the single repository, BSL 1.1, PE `VERSIONINFO` build step, and Release Hub bundling unchanged, and replace only the `sign-fdai-log-win` job in `.github/workflows/cli-release.yml` with a commercial/individual cloud code-signing CA (such as Certum Individual Cloud Code Signing via SimplySign / `signtool.exe` with RFC 3161 timestamping).
