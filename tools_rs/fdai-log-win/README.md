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

All committers, reviewers, and approvers use multi-factor authentication (MFA) on GitHub. When using SignPath.io, the same requirement applies there. GitHub Actions (`windows-latest`) builds unsigned artifacts by default. SignPath signing is optional, requires the `sign_with_signpath` input, and uses the restricted `signpath-release` environment and manual approval.

## Windows runtime portability

The Windows release build links the C runtime statically for `fdai-log-win`, so you
don't need to install the Visual C++ Redistributable solely to run this tool.
The release workflow tests that build and inspects its PE imports before packaging;
an external `VCRUNTIME`, `MSVCP`, or `CONCRT` DLL dependency blocks the artifact.
Other CLI binaries retain their existing build settings.

Verify the executable hash and version on your target server with its normal
Windows protections enabled. Static runtime linkage does not bypass Defender,
SmartScreen, or application-control policy, and is not an incident-detection guarantee.

### Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

## Detection guarantees and limits

`fdai-log-win` is deterministic: it contains no language model, so it cannot invent evidence. It can
still be wrong, so every conclusion states how far the supplied logs support it.

- **Evidence integrity gates "clean".** Each `.evtx` file header, chunk header, and record checksum is verified,
  records the chunk headers claim exist are compared with the records recovered, corrupt record
  frames are resynchronized instead of dropping the rest of a chunk, `EventRecordID` continuity is
  checked per host and channel, long silences while peer hosts kept logging are flagged, and
  hosts that log logons but never process creation (4688 / Sysmon 1) are reported as a blind spot.
  A missing checksum in an offline file or a checksum mismatch in a dirty file degrades evidence;
  the dirty flag is not proof that tampering did not occur. An invalid file-header checksum is
  reported at High severity, including when a trailing chunk and its declared count were both removed.
  An EVTX record frame that yields no event counts as a parsing warning and as record loss.
  The input is shown as partial, including when no events can be recovered.
  Overlapping EventRecordIDs are deduplicated only when host, channel, and timestamp are all known;
  hostless exports cannot suppress another source's record.
  The result is `evidence_integrity` in the JSON report (`sufficient`, `degraded`, `insufficient`).
  When evidence is `insufficient` and nothing was found, the verdict is `InsufficientEvidence`,
  never "no major indicators". Numbering that restarts (a replaced or silently emptied log) is
  reported as `INT-SEQ-RESTART` instead of as lost records, and when fewer than half of the six
  telemetry layers were supplied the level drops to `degraded` (`INT-COVERAGE`) because an absence
  of findings says nothing about the layers that were not supplied.
- **"Confirmed" needs corroboration.** A single high-severity rule hit, a log clear, or an
  audit-policy change is reported as suspected or high-risk, not as a confirmed intrusion. The
  finding may stay Critical, but an isolated log clear or audit-policy removal alone is not an
  independent execution/effect; it cannot corroborate itself. Low-activity hosts with any logon
  and no process-creation event receive a Low evidence-coverage issue.
- **Chains are ordered.** A probe-to-exploit chain needs a blocked probe followed by a verified
  effect from the same source within 24 hours. A password-guessing chain needs at least five
  failures followed by a success within six hours. Unknown timestamps never create a chain or
  merge incidents.
- **Attribution follows the pivot.** A cross-layer episode lists only the hosts, accounts, and
  addresses that tie to its own pivot.
- **Exchange exploit rules are never "blocked".** ProxyLogon, ProxyShell, ProxyNotShell, webshell,
  and cmdlet-abuse findings are not downgraded because of a 3xx/4xx/5xx status.
- **Asset roles are name-token based and conservative.** Provide `--dc-hosts` or `--profile` for
  authoritative Domain Controller and Exchange roles; names such as `mailer-proxy` are not treated
  as Exchange.

Ontology-based hardening keeps observation, inference and verdict separate. The general operator
IP/account allowlist suppresses only spray/brute-force rules; it cannot hide unrelated High or
Medium findings. Offline IoCs accept `ip`, `domain`, `url`, `hash`, and `filename` types (for example
`attacker.example,domain`); typed fields match exactly, and untyped text uses token boundaries.
System-process names are trusted only under rooted Windows system directories; a nested temporary
copy is reportable. High-volume telemetry with a command, target, process, IP, actor, or user-agent
is not skipped. When stream, host, hour, or report caps exclude evidence, `INT-CAP` or
`INT-REPORT-CAP` explicitly degrades sufficiency instead of implying complete coverage. Engine
host/deduplication and finding-reservoir limits emit recovery warnings; endpoint process/file
limits emit `WIN-SYS-COVERAGE-034` once. PowerShell scans the head and tail of oversized blocks
and reports when the middle was omitted.
ZIP and TAR archives reject more than 100,000 entries instead of silently omitting the remainder;
the archive is reported as a collection error, and the caller must not treat it as complete.
The generated collector accepts `-MaxDays N` (default 30; `0` collects all available files), and
writes `collection-failures.txt` for unavailable channels, empty exports, and copy failures.
`collection-manifest.json` records the host, optional `-Role`, requested groups, and per-channel
success/failure; `audit-policy.txt` records the local `auditpol /get /category:*` snapshot when
available. These are collection facts, not proof that a role's required audit policy is enabled.

### Operational acceptance plan

Use the offline report for investigation, not as the sole basis for declaring an incident or
changing a host.

Ontology episodes generated from submitted logs remain suspected even when they warrant urgent
verification and a `likely_compromised` assessment. The `confirmed_intrusion_episodes` field is
retained for report compatibility; these inputs cannot provide independent confirmation.

Production alerting needs the following gates, in order:

| Gate | Acceptance evidence |
| --- | --- |
| Evidence semantics | Denied or permitted share access checks do not count as completed file changes. Repeated access to one file and events separated by more than the correlation window do not count as distinct changes within that window. Missing or empty submitted evidence cannot produce a negative assessment. |
| Incident confidence | Calibrate against separately labeled healthy, maintenance, and incident windows from each server role. Distinguish an access grant, a process action, an observed file change, and independently verified impact. Keep role and time boundaries when combining evidence. |
| Continuous collection | Prove host, role, channel, time range, freshness, origin, and retention for each required source. Test gaps, rotation, backpressure, restart, and duplicate delivery through the chosen Windows Event Forwarding or Azure Monitor path. Collect application, endpoint, and backup evidence separately where needed. |
| Notification delivery | Start in observation mode. Deliver sanitized, deduplicated observations through an authenticated route with durable delivery receipts. Test missing evidence, outage, retry, role isolation, and the full path from event creation to operator-visible alert. |
| Production readiness | Measure missed incidents, false alerts per host-day, p95 event-to-alert time, and lead time before independently verified impact. Sign off per server role against a frozen, representative corpus and a production-like pilot. Published sample results don't replace site-specific validation. |

Track CVE applicability and patch state separately from exploit observations. Product build,
installed role, and patch inventory are required to determine whether a CVE affects a server.
Matching account names across servers are investigation leads, not evidence of lateral movement.
Ransomware or disk-operation indicators from process and script fields warrant review;
a matching name in a file or registry record is not process or file-impact evidence.
Sysmon file operations alone do not establish a browser credential store read, driver load,
tunnel connection, or data transfer.
The offline invariant adapter does not invent activity counts for audit gaps. A recorded log
clear remains a review alert and can indicate missing evidence, but it does not by itself
confirm malicious suppression or establish an intrusion.
An observed Kerberos ticket issuance does not establish complete audit coverage, even on the
same domain controller. A log clear is not proof that an unobserved ticket was never issued.
No finite corpus can establish perfect detection or prove the absence of an incident.

For a pilot, record the expected host list, required channels and audit policies per role,
and the observation window before collection. Do not infer coverage from the input files alone.
Use independent endpoint and retained file evidence to validate file impact, and keep an approved
maintenance and backup schedule as a negative control. Measure an initial p95 alert delivery
target of five minutes while all required sources are healthy. Also demonstrate that every
tested required-source loss becomes inconclusive and that retries do not deliver duplicate alerts.
Agree on incident recall and the alert budget per host-day before evaluating a held-out corpus.

Use separate acceptance cases for the different decisions the operator needs to make:

| Case | Evidence to collect | Passing result |
| --- | --- | --- |
| Healthy operation and approved maintenance | Per-role logs from domain controllers, member/file servers, and each deployed product. Include updates, backups, restore tests, and security scans. | No incident confirmations in the labeled negative controls. Record review alerts per host-day separately. |
| Possible intrusion | Windows Security and System events, Sysmon or endpoint telemetry, and the involved product audit logs. Retain original records and host, session, and event time identifiers. | Distinguish a denied action, an observed action, and independently verified effects. An unrelated server or time window cannot corroborate an incident. |
| Ransomware risk and impact | File-server and endpoint records for the affected paths, plus independently retained file changes or restore comparisons. | A change burst is an investigation lead. Confirm impact only when the separate file evidence establishes damage, and measure any lead time against that evidence. |
| CVE exposure versus observed activity | Trusted product edition, build, patch inventory, and relevant exposure or mitigation settings. Collect audit records separately. | Affected build and observed suspicious activity are distinct answers. Missing inventory leaves applicability unknown, even if no suspicious events appear. |
| Collection interruption | Exercise Windows Event Forwarding or the selected collector with disabled auditing, backlog, rotation, clock drift, host restart, and disconnects. | Every tested required-source loss is visible and cannot produce a clean assessment. Reconnect and replay preserve evidence without multiplying incidents. |
| Notification delivery | Exercise the selected authenticated destination with invalid credentials, interruption, service restart, and duplicate retry. Measure from event time to the destination receipt. | Unacknowledged notifications stay pending or failed. Repeated deliveries of the same identifier produce no duplicate alert at the receiver. Measure p95 against the five-minute target. |

Passing a local replay does not approve collection or delivery for production. Record results for
the exact version, server roles, audit configuration, retention, and notification route before
using alerts for incident response. Until then, use observation mode and human review.

The file-activity rule reports operations on distinct targets within 60 seconds. It uses Windows
Security event 4663 for audited file rights, or Sysmon event 23/26 for observed deletions
(40 distinct targets). Sysmon event 11 creation or overwrite bursts are separate review leads
(100 distinct targets). It does not
use event 5145 access checks as proof of writes, and it does not verify encryption. Late records
outside the retained window are reported as a coverage gap, not grouped into the current window.
Process access with an unresolved call stack is not evidence that code was injected. Repeated
injection-capable access observations for the same source and target image on one host are
coalesced per analysis. Actual thread creation and process tampering are evaluated separately.
The report-wide ransomware stage summary is a review lead. It does not establish a shared
host or time window and cannot confirm an incident on its own.
The same limit applies to report-wide combinations of audit changes and anomalies, web
and host activity, credential and remote activity, and defense impairment and potential impact.
Shared host, account, or IP identifiers in a report-wide kill-chain summary do not prove event
ordering or causation. For Sysmon, a process handle with memory-read rights is not a credential
dump. File names and registry object names are not executed commands. SQL Server audit mentions
of command or OLE automation are review signals, not proof that a server child process ran.

Pass the extracted collector directory to keep its collection manifest and failure log with the
events. Recorded failures and a selected window with no recovered events prevent a negative
assessment. A successful manifest does not independently attest the completeness of the inputs.

Use `--require-channel FILE01.example.test=Security` to require dated events from an explicit
host and channel in the selected analysis window. Repeat the option for each required pair.
An event from a different host or outside the window cannot satisfy the requirement. This checks
presence, not transport authenticity, completeness, or freshness within the window.

For a local observation-mode handoff, use `--report-observation-json observation.json`.
This output uses the `fdai.log_win_observation.v1` schema. It reports the assessment,
aggregate finding counts, and separate `security_review` and `collection_review` flags.
Both flags can be true when a positive finding survives a collection gap.
The summary omits host and account identifiers, source paths, and raw event text. Keep it
separate from `--report-json`, which writes full forensic evidence and does not apply report
masking. Write each run to a distinct path in an operator-controlled directory and consume the
summary only after the command succeeds. The summary does not independently verify an
incident, deliver a notification, or acknowledge receipt.

#### Queueing observations and recording receipts

Use an operator-protected local directory on a filesystem that supports hard links, such as
local NTFS. The producer is responsible for writing the observation once per immutable capture
batch and remembering its batch ID. Use a fresh random 128-bit ID in lowercase hexadecimal for
each batch. Use the same ID, observation, and receiver key on retry.

```text
fdai-log-win outbox enqueue <directory> <batch-id> observation.json receiver-key.hex
fdai-log-win outbox status <directory> <batch-id>
fdai-log-win outbox acknowledge <directory> receipt.json
```

`enqueue` accepts only the minimal observation schema and pins the destination's raw Ed25519
public key (64 lowercase hexadecimal characters). Keep the private key at the receiver.
Enqueue writes `<batch-id>.observation.json` atomically without replacing an existing record.
A conflicting payload or key for the same batch ID is an error. The CLI prints `pending` until
it verifies an acknowledgment for that record. Keep the directory and public key input protected
from untrusted writers. After a restart, resume with the same directory and batch ID. A staging
file left by an interrupted process is not a published record.

An external delivery adapter sends the exact envelope bytes. The receiver should durably
deduplicate by batch ID and envelope digest before acknowledging. It signs these UTF-8 bytes
using Ed25519, with a newline after every line, including the final digest line:

```text
fdai.log_win_observation_receipt.v1
<batch-id>
<lowercase SHA-256 of exact envelope bytes>
```

Return the receipt as JSON with `schema` (`fdai.log_win_observation_receipt.v1`),
`batch_id`, `envelope_sha256`, and `signature` (128 lowercase hexadecimal characters).
`acknowledge` checks the pinned key and record digest before writing
`<batch-id>.receipt.json`. `status` revalidates the stored receipt and returns an error if it
is corrupt. A valid receipt proves acknowledgment by that key, not that an administrator read
the alert or that an incident occurred. The outbox does not collect logs, send network requests,
or replace the pilot checks for collector and delivery behavior.

#### Public replay evidence

The [Nextron v0.8.5 Azure Windows Server 2022 baseline](https://github.com/NextronSystems/evtx-baseline/releases/tag/v0.8.5)
Sysmon export contained 1,393,959 events. In a before-and-after run of the same file,
findings fell from 4,928 to 4,752, Critical findings from 145 to 17, and episodes
classified as confirmed by the analyzer from five to three. It still reported
`likely_compromised` with degraded evidence. The remaining Critical findings include
security-rule filenames, browser profile file creation, and process thread or tampering
events. This baseline does not pass the incident-confirmation gate.

The pinned [Splunk Conti Sysmon sample](https://github.com/splunk/attack_data/blob/5950536c6392deaf5332da997ce41c48f4ac4e05/datasets/malware/conti/inf1/windows-sysmon.log)
retained all 4,037 events and one file-activity review signal, with no episode classified as
confirmed. The sample does not contain independent before-and-after file contents, so it
cannot validate encryption impact or alert lead time.

### Ontology hardening rollout

1. **Evidence first:** preserve collection failures and explicit caps; do not turn missing evidence
   into a clean verdict. Retain the host, channel, event time, source and exclusion reason.
2. **Meaning and correlation:** scope allowlists to rule families; type IoCs; anchor process paths;
   require independent effect evidence for cross-layer inference and preserve ambiguous events.
3. **Operational gates:** verify role-specific audit policy and retention, trusted forwarding and
   clock offset, approved maintenance windows, and independent EDR/backup/DB/edge exports. These
   cannot be inferred from an offline file. Add labeled host/OS/role-specific benign and attack
   controls before changing thresholds or claiming field precision.
4. **Release gate:** keep paired regressions and corpus recall separate from detection false
   positives and from alert volume; preserve report truncation and abstention explicitly. Do not
   claim universal 100% detection from finite captures or from structural checksums alone.

The 55-item ROI backlog is tracked by implementation boundary: 1-5 evidence/collection, 6-10
identity/time/suppression/IoC, 11-20 path/audit/correlation/caps, 21-29 endpoint/AD/EDR,
30-41 Exchange/IIS/RDP/WMI/OS, 42-47 SQL/backup/Linux/edge/virtualization/containers, and
48-55 collection/reporting/quality. The collector, explicit caps, typed IoC, rooted paths, and
isolated anti-forensics verdict are implemented; role-specific policy, external inventory and
labeled operational data still require operator evidence. Existing detectors are not a claim
of field precision for each domain.

Known limits: checks are structural and rule-based, not proof of absence; a file that Windows marks
dirty (still open for writing) only reports stale checksums; record-ID gaps can also come from a
rotated archive that was not supplied; endpoint technique rules (`WIN-SYS-*`) need Sysmon or
process-creation auditing and only see what those sources record.

### Endpoint technique coverage

The `WIN-SYS-*` rule families cover process lineage and command-line techniques (Sysmon 1, Security
4688), registry and file persistence (Sysmon 11/12/13), module and driver loading (Sysmon 6/7),
process access, named pipes, network and DNS (Sysmon 3/10/17/18/22), PowerShell script blocks
(4104/800), and a few Security/System events. Rules key on structure (parent and child, signed
state, path class, registry key plus value, `OriginalFileName`, integrity-level jumps) so routine
administration stays silent.

### Measuring detection quality

`cargo test -p fdai-log-win --test evaluation` scores labeled synthetic cases for precision and
recall. To score a real corpus, point `FDAI_LOG_WIN_EVAL_CORPUS` at a directory containing
`manifest.json` (`[{"file": "sample.evtx", "label": "attack"}, ...]`) and optionally set
`FDAI_LOG_WIN_EVAL_MIN_PRECISION` and `FDAI_LOG_WIN_EVAL_MIN_RECALL` (defaults 0.90 and 0.80).

To survey a directory of real attack-technique `.evtx` captures (for example the public
`EVTX-ATTACK-SAMPLES` set, which is GPL-licensed and must not be committed here), set
`FDAI_LOG_WIN_EVAL_EVTX_DIR` and run `cargo test -p fdai-log-win --test evaluation real_evtx --
--nocapture`. Every file there is malicious, so the survey reports parse success, EVTX integrity
false positives, and recall only; precision still needs a labeled benign corpus. Optional floors:
`FDAI_LOG_WIN_EVAL_EVTX_MIN_PARSE` (default 0.99) and `FDAI_LOG_WIN_EVAL_EVTX_MIN_DETECT`
(default 0.0). On the 278-file public set, all files parsed, no intact file was flagged by the
checksum or record-accounting checks, and the share of files with at least one finding rose from
41% to 94.2% (262 files, 243 with an alert-level verdict) with the endpoint technique rules; two
earlier detections (`bits_openvpn`, ordinary BITS traffic to CDN hosts, and an MSI install flagged
only for its file creation times) were dropped on purpose when those rules stopped flagging routine
behavior. The 16 files without a finding are captures
whose only signal is an event that a legitimate action produces too, so flagging them would only add
false positives:

| Reason | Files | Why no rule fires |
| --- | --- | --- |
| Event Log service crash or restart without a stop record | 2 | The capture holds service `running` records or a named-pipe event, not the stop or the crash report. |
| RDP connection telemetry from private addresses | 5 | Terminal Services 1149, RdpCoreTs 104 and 168, a SharpRDP Sysmon trace, WinRM 169; the source is an internal address. |
| Sysmon network, pipe, and registry telemetry | 3 | One or two `srvsvc` pipe connects by the system process, and machine-account secret rotation, look like normal system activity. A burst of six or more distinct pipes within a minute is reported instead. |
| Target-side artifacts of a remote action | 6 | A WMI provider host start, a local-path MSI transaction, an MSI install whose only signal was routine file creation times, an ETW RPC trace without the Netlogon interface, an SMB connect from the system process, and ordinary BITS jobs. |

### Measuring false positives on real benign logs

Set `FDAI_LOG_WIN_EVAL_BENIGN_EVTX_DIR` to a directory of ordinary Windows logs (the sample set of
the Apache-2.0 `evtx` parser project works; files whose name contains `bad` or `dirty` are skipped
as intentionally corrupted fixtures) and run `cargo test -p fdai-log-win --test evaluation
real_benign -- --nocapture`. Add `FDAI_LOG_WIN_EVAL_BENIGN_VERBOSE=1` to print every Medium-or-higher
finding and the basis of each alert verdict. Optional caps: `FDAI_LOG_WIN_EVAL_BENIGN_MAX_ALERT_RATE`
and `FDAI_LOG_WIN_EVAL_BENIGN_MAX_MEDIUM_PER_1000`.

Two public sets are used. The Apache-2.0 `evtx` parser sample set gave the first measurement
(30 files, 85,385 events, 199 Medium-or-higher findings, 2.33 per 1,000 events). Fixing what it
exposed brought that set to 18 findings (0.21 per 1,000 events), but a second, larger set showed the
first set had been overfitted: the Apache-2.0 `evtx-baseline` goodware logs (Windows 7, 10, Server
2022, and a Server 2022 domain controller, 322 files, 132,984 events) produced 968 findings (7.28 per
1,000 events) and 24 alert-level files. Triage found general defects rather than tuning gaps:

- Boot-configuration values were read with the Yes and No codes reversed, so a normal boot looked
  like test signing while real kernel debugging was missed.
- Every Windows Firewall rule add, change, and delete (768 findings) was treated as tampering.
- Defender configuration events were treated as tampering whether or not protection was weakened.
- A local console session reporting the address `LOCAL` was treated as a public RDP source, the same
  class as a host name or loopback address being counted as a password-spray source.
- Native PowerShell 2.0 hosts were treated as downgrade attacks, and the built-in WMI event-log
  consumer as a persistence subscription.
- The Event Log service stopping at shutdown, a bulk audit-policy reset by the system identity, the
  spooler registering print components, setup-time boot programs, and the HomeGroup account were
  treated as evasion or persistence. An unrelated Windows Store `AddKey` event matched a cloud
  credential rule, and a script that only read file timestamps matched timestomping.
- The exact Discord per-user Run-key updater command and the Windows Desktop Runtime installer RunOnce lifecycle are treated as installer activity; other Run-key payloads and IFEO writes remain high-severity persistence signals.
- Sysmon 25 `Image is locked for access` without a resolvable process is not evidence of process replacement; known-process tampering and image replacement remain critical.
- Notepad++ installer localization XML under its own temporary extraction directory is not timestomping; other temporary targets and script-host timestamp changes remain reportable.
- The system spooler creating built-in fax and TCP/IP print-monitor keys is routine; monitor value changes and other writers remain reportable.
- Vendor updater exemptions for writes to protected install directories require an installer basename, a vendor directory component, and explicit valid-signature evidence with a matching Signer or Publisher; any supplied Company must agree; unsigned and spoofed installer paths remain high-severity module planting. System utilities copied outside their protected Windows paths cannot suppress this finding.
- Isolated or unreapplied SYSTEM audit-policy removals remain Critical and set anti-forensics; only five distinct removals on the same host within ten seconds qualify as a Low bulk review item. A matching reapply still cancels the removal.
- Earlier fixes: shadow-copy device names matched as NTDS extraction, anonymous logons as NTLMv1 or
  pass-the-hash, the system account provisioning the first administrator, Sysmon service starts,
  ordinary service-account logons as privilege jumps, and RDP time-zone events as log clears.

After the fixes the larger set yields 2 findings (0.015 per 1,000 events) and 2 of 322 files (0.6%)
with an alert-level verdict, and the four Sysmon logs of 60 MB or more that were kept out of that
set (two are measured below) fell from 400 to 232 findings per two files after the same kind of
triage. The remaining ones are observations to review rather than detection
errors: Defender Tamper Protection toggled off in a lab VM, and the Event Log service stopping in a
Windows 7 image-preparation log with no shutdown record. The first set keeps a few more such observations: RDP sessions from
a public address, a remote-support service installed on a workstation, a service started from a
temporary test directory, a person adding a local administrator, and an Active Directory incident
capture. Suppress known-good ones with the allowlist.

A third measurement used the full v0.8.5 release of the same `evtx-baseline` project, which adds
more hosts: 639 analyzable files below 100 MB, 262,950 events. It first produced 38 Medium-or-higher
findings (0.145 per 1,000 events, 13 alert-level files) and exposed three more general defects: the
firewall service resetting its own dynamic store through a service host (2033), a provisioning tool
wrapping `script.ps1 -Param value` in `-EncodedCommand`, and two more software vendors' CDNs in BITS
jobs. After fixing them and the defects below it yields 23 findings (0.087 per 1,000 events) and 10 alert-level files
(1.6%). What remains are observations a reviewer should see: RDP from a public address, an audited
LSASS handle opened with read rights by an editor (the same mask a credential dumper uses), a
remote-support service, an installer service started from a temporary folder, Defender protection toggles, and a system log
clear in an evaluation image. An antivirus vendor's own driver name no longer counts as a vulnerable-driver indicator when the image is that vendor's launcher or sits under the drivers or Program Files directories, unless the command installs a kernel service; likewise a security product under Program Files reading LSASS is exempt, while a same-named binary in a user-writable folder is still reported. The audited LSASS handle from a user-installed editor is deliberately kept: it carries the same access mask a dumper requests.

The large Sysmon logs are a harder test: they record software installs on a developer workstation
and a freshly built server, which look like attacks to any rule that cannot see the installer's
intent. Triage found more general defects (servicing writes under `HKLM\Schema\wcm://` that mirror
setting names such as `AppInit_DLLs`, the console subsystem and service host creating threads,
installers and browsers changing file creation times, the .NET native-image cache counted as
unsigned code, and the session manager creating registry links at boot). What remains there is
installer behavior from a user-writable path, such as an installer writing modules into program
directories and the same modules being loaded unsigned, which is indistinguishable from a dropper
without publisher or reputation data, so it stays reported.

Scale was measured with the release build: a 129 MB Sysmon log took 9.2 s at 37 MB resident memory,
a 222 MB log 15.3 s at 47 MB, a 799 MB log (749,437 events) 58.7 s at 71 MB, and a 2.3 GB log
(1,441,177 events) 162 s at 119 MB, so memory grows far slower than the log and throughput stays
near 14 MB/s. The 2.3 GB log, an installer-heavy workstation capture, emitted 440,990 findings of
which 200 are Medium or higher (0.139 per 1,000 events); the rest are low-severity observations.
Surveying all eight logs above 100 MB (6,348,289 events; the survey keeps at most 200 Medium-or-higher findings per file) gave 1,367 Medium-or-higher findings, 0.215 per 1,000 events, and every file is alert-level after the LSASS path exceptions. These are installer, update, and rule-testing stress captures, so the rate is an upper bound for a quiet host. The survey exposed another general defect: the WMI provider host, the Windows Installer, and similar system components opening LSASS were reported unless run from their own system folders.

Raw-event triage also found normal IIS setup registering built-in native modules, non-executable detection-signature files named after tools, Defender's platform engine creating remote threads, Office's integrator setting IFEO mitigation options (including scanost and scanpst), and generic installer executables changing package timestamps. The same-vendor DLLs of an installed program and Microsoft .NET assemblies extracted beside a setup frontend may have an unavailable signature; invalid signatures and different vendor paths remain reportable. These exclusions require process, path, and event semantics: arbitrary IIS module paths, user-path copies of the same binaries, non-installer timestamp changes, and executable attack artifacts remain reportable. The `WIN-SYS-LATERAL-031` samples were SMB share and anonymous-share policy writes, not the named-pipe burst; no pipe-burst false positive was observed in the large set. The 1,367 count is capped per file and can remain unchanged when lower-priority findings backfill a corrected rule.

Named-pipe burst detection retains the one-minute event-time window across out-of-order records
from overlapping inputs and keeps distinct pipe names when duplicate connections fill the bounded
buffer. Events more than a minute behind the latest observed connection do not change that window.

A 551 MB domain-controller log took 38.8 s at 68 MB (428,776 events), a 1.7 GB workstation log 133 s at 75 MB (1,725,102 events), and a 2.2 GB server log 167 s at 96 MB (1,393,959 events).

Fixing the timestamp rule dropped one more attack capture: `Exec_sysmon_meterpreter_reversetcp_msipackage`
had been flagged only because `msiexec` changed file creation times, which every MSI install does,
so attack coverage would be 258 of 278 files; the detections added afterwards (a crash of the Event Log service reported through the error-reporting host, a Control Panel applet opened from a user-writable path, a Remote Desktop `MS_T120` channel probe, and a burst of distinct named-pipe connects by the system process) bring it to 262 of 278 files (94.2%).

Rules that depend on value semantics were checked against the raw events. Windows Firewall rule
additions and changes (2004, 2005) that expose a management port or a user-path program are
reported (the Windows 11 build adds 2097, 2071, and 2099 for added and modified rules), as are a profile turned off or the default inbound action set to allow (2002, 2003, 4950), a rule deleted by a
script host or user-path program (2006, 2052), and all rules deleted by anything other than the firewall
service's own service-host identity (2033). The 2002, 2003, and 4950 layout follows the vendor documentation; no
sample with those events exists in either corpus, so it is covered by a synthetic case only. A rule
whose id is not a GUID is treated as a predefined Windows rule only when the modifying program is
also not a script host or user-writable, so a forged predefined id from an intruder's tool is still
reported. A bulk audit-policy reset by the
system identity is kept at Low severity because it cannot be told from an intruder who holds that
identity.

Both sets are small and come from a handful of hosts, so the rates are regression guards and defect
finders, not estimates of field precision. Labeled cases in
`sysmon_labeled_cases_measure_precision_and_recall` and
`host_event_labeled_cases_keep_routine_noise_below_the_alert_threshold` keep each fixed defect from
returning: every benign look-alike is paired with the real technique, so a fix that silences the
rule altogether fails too. Each fix was reverted on its own to confirm that exactly its case fails.
Extend them whenever a rule is added. Set `FDAI_LOG_WIN_EVAL_BENIGN_DUMP_RULE` to a comma-separated
list of rule ids or finding-status substrings to print up to three raw samples per rule and status in each file, and the survey prints
the top benign finding rules at the end.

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
