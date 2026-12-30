// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- MICROSOFT 365 MAIL (Settings > integrations) ---------------- */
    // Connects report mail (sent by the console) and alert mail (sent by Core) to Microsoft Graph. No
    // field accepts a secret. The check only signs in; a test mail is the one proof that the mailbox
    // accepts this connection. Core can run as another managed identity, so it is checked separately.
    (() => {
      const mm = window.fdaiMandatoryMonitoring;
      const { el, tr } = mm;
      const $ = (id) => document.getElementById(id);
      const API = "/api/v1/settings/integrations/graph-mail";
      const GUID = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
      const PLAIN_ADDRESS = /^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+$/;
      const PLAIN_ORIGIN = /^https?:\/\/[A-Za-z0-9.-]+(?::\d+)?$/;
      const CARD_PATH = "/settings/integrations";
      /**
       * Where Microsoft returns after the approval; the app registration lists the same address. It opens
       * without a Console sign-in and forwards the answer to CARD_PATH.
       */
      const RETURN_PATH = "/setup/mail-approval";
      const APPROVAL_KEY = "fdai-graph-mail-approval";
      const APPROVAL_TRIES = 12;
      const APPROVAL_WAIT_MS = 5000;
      let approval = takeApproval();
      const openFromHash = mm.linkedCard("slGraphMailCard");
      let current = null;
      /** The form is open: nothing is saved yet, or the operator chose to change the connection. */
      let editing = false;
      let check = null;
      /** The form values that `check` belongs to, so an old result never sits beside new values. */
      let checkedFor = "";
      /** Managed identities named by the last check; the setup commands need them. */
      let identities = {};
      let identitiesAsked = false;
      /** Command blocks the operator opened, so a redraw keeps them open. */
      const openCommands = new Set();
      let busy = "";
      /** A function, so the message follows a language change. */
      let message = null;

      const field = (id) => $(id).value.trim();
      const isOther = () => $("slGraphMailOther").checked;
      const formKey = () => JSON.stringify(formValues()).toLowerCase();
      const shownCheck = () => (check && checkedFor === formKey() ? check : null);
      /** A signed-in sender account sends the mail instead, so this connection only waits. */
      const isIdle = () => Boolean(current?.connection) && current.in_use === false;
      const unreadable = () => Boolean(current?.request_failed || current?.settings_readable === false);
      function formValues() {
        const other = isOther();
        return {
          sender: field("slGraphMailSender"),
          tenant_id: other ? field("slGraphMailTenant") : "",
          client_id: other ? field("slGraphMailClient") : "",
        };
      }
      function isDirty() {
        const saved = current?.connection;
        const form = formValues();
        const same = (a, b) => (a || "").toLowerCase() === (b || "").toLowerCase();
        return !["sender", "tenant_id", "client_id"].every((key) => same(form[key], saved?.[key]));
      }
      function fillForm() {
        const saved = current?.connection;
        $("slGraphMailSender").value = saved?.sender || "";
        $("slGraphMailTenant").value = saved?.tenant_id || "";
        $("slGraphMailClient").value = saved?.client_id || current?.prepared_app_id || "";
        $("slGraphMailOther").checked = current?.mode !== "same_tenant";
      }
      function timeText(iso) {
        const d = new Date(iso);
        return Number.isNaN(d.getTime()) ? "-" : d.toLocaleString(mm.isEn() ? "en-US" : "ko-KR");
      }

      function codeText(raw) {
        const code = String(raw || "");
        const federation = tr("앱 등록의 페더레이션 자격 증명이 이 서비스의 관리 ID와 맞지 않습니다. 1단계의 명령으로 앱을 고치세요.", "The app registration's federated credential does not match this service's managed identity. Correct the app with the command in step 1.");
        const known = {
          not_configured: tr("연결 정보를 입력하세요.", "Enter the connection details."),
          sender_required: tr("발신 주소를 입력하세요.", "Enter the sender address."),
          invalid_sender: tr("발신 주소 형식이 올바르지 않습니다.", "The sender address is not valid."),
          invalid_tenant_id: tr("Microsoft 365 테넌트 ID는 GUID 형식이어야 합니다.", "The Microsoft 365 tenant ID must be a GUID."),
          invalid_client_id: tr("앱(클라이언트) ID는 GUID 형식이어야 합니다.", "The application (client) ID must be a GUID."),
          tenant_and_client_go_together: tr("테넌트 ID와 앱 ID가 모두 필요합니다. 2단계에서 관리자 승인을 받거나 값을 직접 입력하세요.", "Both the tenant ID and the application ID are needed. Get the administrator approval in step 2, or enter the values yourself."),
          saved_settings_unreadable: tr("저장된 설정을 읽을 수 없습니다. 다시 저장하세요.", "The saved settings are unreadable. Save them again."),
          managed_identity_unavailable: tr("관리 ID를 사용할 수 없습니다. 로컬에서 실행하는 서비스에는 관리 ID가 없으므로 Azure에 배포된 환경에서 점검하세요.", "No usable managed identity. A service that runs locally has none, so check from the Azure deployment."),
          system_assigned_identity: tr("시스템 할당 관리 ID는 다른 테넌트 연결에 쓸 수 없습니다. 이 서비스에 사용자 할당 관리 ID를 연결하세요.", "A system-assigned identity cannot connect to another tenant. Give this service a user-assigned managed identity."),
          aadsts_700016: tr("Microsoft 365 테넌트에서 이 앱을 찾을 수 없습니다. 2단계에서 관리자 승인을 받으세요.", "The app was not found in the Microsoft 365 tenant. Get the administrator approval in step 2."),
          aadsts_7000229: tr("Microsoft 365 테넌트에 이 앱이 추가되지 않았습니다. 2단계에서 관리자 승인을 받으세요.", "The app has not been added to the Microsoft 365 tenant. Get the administrator approval in step 2."),
          aadsts_90002: tr("Microsoft 365 테넌트를 찾을 수 없습니다. 테넌트 ID를 확인하세요.", "The Microsoft 365 tenant was not found. Check the tenant ID."),
          aadsts_70021: federation,
          aadsts_700211: federation,
          aadsts_700212: federation,
          aadsts_700213: federation,
          tenant_wide_mail_send: tr("로그인한 앱이 테넌트의 모든 사서함으로 보낼 수 있습니다. Entra ID의 Mail.Send 권한을 제거하고 사서함 권한 단계의 명령으로 발신 사서함 하나로 제한하세요.", "The signed-in app can send as every mailbox in the tenant. Remove the Mail.Send permission in Entra ID and limit it to the sender mailbox with the command in the mailbox permission step."),
          confirm_with_test_mail: tr("사서함 권한은 로그인만으로 알 수 없습니다. 시험 메일로 확인하세요.", "Signing in does not show the mailbox permission. Confirm it with a test mail."),
          settings_read_only: tr("이 콘솔은 읽기 전용이라 저장할 수 없습니다.", "This console is read-only, so nothing was saved."),
          settings_unreadable: tr("설정 저장소를 읽지 못했습니다. 잠시 후 다시 시도하세요.", "Could not read the settings store. Try again shortly."),
          settings_persistence_failed: tr("데이터베이스에 저장하지 못했습니다. 잠시 후 다시 시도하세요.", "Could not save to the database. Try again shortly."),
          invalid_recipient: tr("받는 주소 형식이 올바르지 않습니다.", "The recipient address is not valid."),
          core_not_configured: tr("Core 주소가 설정되지 않아 알림 메일을 점검하지 못했습니다.", "The Core address is not set, so alert mail was not checked."),
          core_unreachable: tr("Core에 연결하지 못해 알림 메일을 점검하지 못했습니다.", "Could not reach Core, so alert mail was not checked."),
          core_refused: tr("Core가 콘솔의 점검 요청을 거부해 알림 메일은 확인하지 못했습니다. Core를 콘솔과 같은 버전으로 업데이트하세요.", "Core refused the console's check, so alert mail is not confirmed. Update Core to the same version as the console."),
          core_unsupported: tr("Core가 이전 버전이라 Microsoft 365로 알림 메일을 보낼 수 없습니다. Core를 업데이트하세요.", "This Core version cannot send alert mail through Microsoft 365. Update Core."),
          core_invalid_response: tr("Core의 점검 결과를 읽지 못했습니다. 잠시 후 다시 시도하세요.", "Could not read the check result from Core. Try again shortly."),
          check_busy: tr("다른 점검이 진행 중입니다. 잠시 후 다시 시도하세요.", "Another check is running. Try again shortly."),
          mail_connection_changed: tr("다른 곳에서 발송 방법이 바뀌었습니다. 화면을 새로 고친 뒤 다시 시도하세요.", "The way to send was changed elsewhere. Refresh the page and try again."),
          mail_logic_app_not_prepared: tr("메일용 Azure Logic App이 이 배포에 없습니다. FDAI를 다시 업데이트하세요.", "This deployment has no Azure Logic App for mail. Update FDAI again."),
          sign_in_needed: tr("발신 계정의 로그인이 없거나 만료되었습니다. 다시 로그인하세요.", "The sender account is not signed in, or its sign-in expired. Sign in again."),
          signed_in_account_changed: tr("확인한 계정과 지금 로그인된 계정이 다릅니다. 화면에 표시된 계정을 확인하세요.", "The signed-in account is not the one you confirmed. Check the account shown on the screen."),
          console_address_unknown: tr("이 콘솔의 주소를 확인하지 못해 로그인을 시작할 수 없습니다. 콘솔의 공식 주소로 다시 접속하세요.", "The sign-in cannot start because this address is not known as the console's. Open the console at its official address."),
          azure_http_403: tr("콘솔의 관리 ID에 Azure 메일 연결을 관리할 권한이 없습니다. FDAI를 다시 업데이트하세요. 방금 업데이트했다면 몇 분 뒤 다시 시도하세요.", "The console's managed identity may not manage the Azure mail connection. Update FDAI again. If you just did, try again in a few minutes."),
          azure_http_404: tr("Azure에서 메일 연결을 찾을 수 없습니다. FDAI를 다시 업데이트하면 새로 만듭니다.", "The mail connection was not found in Azure. The next FDAI update creates it again."),
          mail_attachments_over_3mb: tr("첨부 파일이 3 MB를 넘어 보내지 않았습니다.", "Not sent, because the attachments are over 3 MB."),
          request_failed: tr("콘솔 서버에 요청하지 못했습니다.", "The request to the console server failed."),
        };
        if (known[code]) return known[code];
        const nested = code.match(/^graph_(?:identity|m365_sign_in)_failed:(.+)$/);
        if (nested) return codeText(nested[1]);
        if (/^graph_mail_http_status_403\b/.test(code)) {
          return tr(`사서함이 발송을 거부했습니다. 사서함 권한 단계의 Exchange 권한을 확인하세요. 권한 변경은 반영까지 최대 2시간이 걸립니다. (${code})`, `The mailbox refused the mail. Check the Exchange permission in the mailbox permission step. Permission changes can take up to 2 hours. (${code})`);
        }
        if (/^graph_mail_http_status_404\b/.test(code)) {
          return tr(`발신 사서함을 찾을 수 없습니다. 주소와 Exchange Online 라이선스를 확인하세요. (${code})`, `The sender mailbox was not found. Check the address and its Exchange Online license. (${code})`);
        }
        if (/^graph_(?:unreachable|timeout|connection_lost)$/.test(code)) {
          return tr("Microsoft Graph에서 응답을 받지 못했습니다. 콘솔의 아웃바운드 네트워크를 확인하세요.", "Microsoft Graph did not answer. Check the console's outbound network.");
        }
        if (/^entra_(?:timeout|connection_failed|body_read_failed)$/.test(code)) {
          return tr("Microsoft Entra에 연결하지 못했습니다. 콘솔의 아웃바운드 네트워크를 확인하세요.", "Could not reach Microsoft Entra. Check the console's outbound network.");
        }
        if (/^mail_logic_app_http_(?:401|403)$/.test(code)) {
          return tr(`메일용 Logic App이 이 서비스의 관리 ID를 거부했습니다. FDAI를 다시 업데이트하세요. (${code})`, `The mail Logic App refused this service's managed identity. Update FDAI again. (${code})`);
        }
        if (/^outlook_refused_(?:401|403)$/.test(code)) {
          return tr(`Outlook이 발신 계정을 거부했습니다. 다시 로그인하세요. 조직의 조건부 액세스 정책이 막을 수도 있습니다. (${code})`, `Outlook refused the sender account. Sign in again. A Conditional Access policy can also block it. (${code})`);
        }
        if (/^outlook_refused_/.test(code)) {
          return tr(`Outlook이 메일을 거부했습니다. 받는 주소와 발신 계정의 사서함을 확인하세요. (${code})`, `Outlook refused the mail. Check the recipient address and the sender's mailbox. (${code})`);
        }
        if (code === "mail_logic_app_unreachable") {
          return tr("메일용 Logic App에 연결하지 못했습니다. 이 서비스의 아웃바운드 네트워크에서 *.logic.azure.com을 허용했는지 확인하세요.", "Could not reach the mail Logic App. Check that this service's outbound network allows *.logic.azure.com.");
        }
        if (/^mail_logic_app_(?:timeout|connection_lost|no_answer)$/.test(code)) {
          return tr("메일용 Logic App에서 확실한 응답을 받지 못했습니다. 메일이 나갔을 수도 있으니 받은 편지함을 먼저 확인하세요.", "The mail Logic App gave no clear answer. The mail may have gone out, so check the inbox first.");
        }
        if (/unauthorized|forbidden|auth|role|owner/i.test(code)) {
          return tr(`이 작업을 할 권한이 없습니다. (${code})`, `You are not allowed to do this. (${code})`);
        }
        return tr(`실패 코드: ${code || "-"}`, `Failure code: ${code || "-"}`);
      }

      function badgeMeta() {
        if (!current) return ["neutral", tr("확인 중", "Checking")];
        if (current.request_failed || current.settings_readable === false) return ["neutral", tr("상태를 알 수 없음", "Status unknown")];
        if (current.settings_error) return ["sec", tr("설정 오류", "Settings error")];
        if (!current.connection) return ["neutral", tr("설정 안 됨", "Not set up")];
        if (isIdle()) return ["neutral", tr("사용 안 함", "Not in use")];
        if (!current.last_test) return ["sre", tr("시험 메일 필요", "Test mail needed")];
        return current.last_test.accepted ? ["live", tr("연결됨", "Connected")] : ["sec", tr("시험 발송 실패", "Test mail failed")];
      }
      function statusView() {
        if (!current) return [];
        if (unreadable()) {
          return [mm.notice(tr("메일 연결 설정을 읽지 못했습니다", "Could not read the mail connection"), codeText(current.request_failed ? "request_failed" : "settings_unreadable"), hydrate)];
        }
        const out = [];
        if (current.settings_error) out.push(el("p", { text: codeText(current.settings_error) }));
        if (isIdle()) {
          out.push(el("p", { cls: "mm-muted", text: tr("지금은 로그인한 발신 계정으로 메일을 보냅니다. 이 연결로 바꾸려면 '연결 변경'을 누른 뒤 '점검하고 저장'을 누르세요.", "Mail is now sent from the signed-in sender account. To use this connection instead, press Change connection, then Check and save.") }));
        }
        if (current.source === "environment") {
          out.push(el("p", { cls: "mm-muted", text: tr("배포 환경 변수의 설정을 사용 중입니다. 여기서 저장하면 저장한 값이 우선합니다.", "Using the deployment's environment settings. Values saved here take priority.") }));
        }
        if (current.db_writes_allowed === false) out.push(el("p", { cls: "mm-muted", text: codeText("settings_read_only") }));
        return out;
      }

      function stepList(steps, identityName) {
        const names = {
          settings: tr("입력한 설정", "Settings"),
          identity: identityName,
          m365_sign_in: tr("Microsoft 365 테넌트 로그인", "Microsoft 365 tenant sign-in"),
          permission: tr("사서함 발송 권한", "Mailbox send permission"),
        };
        const states = {
          passed: ["live", tr("정상", "OK")],
          failed: ["sec", tr("실패", "Failed")],
          warning: ["sre", tr("주의", "Warning")],
          unknown: ["neutral", tr("확인 필요", "Not confirmed")],
          skipped: ["neutral", tr("점검 안 함", "Not checked")],
        };
        return el("dl", { cls: "mm-facts" }, (steps || []).flatMap((s) => [
          el("dt", { text: names[s.id] || s.id }),
          el("dd", {}, mm.badge(...(states[s.status] || states.unknown)), s.code ? el("p", { cls: "mm-muted", text: codeText(s.code) }) : null),
        ]));
      }
      /** Core's identity, only when it is not the console's own. */
      function coreIdentity() {
        const { console: own, core } = identities;
        return core?.object_id && core.object_id !== own?.object_id ? core : null;
      }
      const problemOf = (steps, status) => (steps || []).find((s) => s.status === status);
      /** `{badge: [tone, label], notes: [text]}` for report mail, which the console sends. */
      function reportOutcome(result, last) {
        const steps = result?.steps;
        const failed = problemOf(steps, "failed");
        if (failed) return { badge: ["sec", tr("연결 안 됨", "Not connected")], notes: [codeText(failed.code)] };
        const warning = problemOf(steps, "warning");
        const notes = warning ? [codeText(warning.code)] : [];
        if (last?.accepted) {
          return {
            badge: ["live", tr("발송 확인됨", "Delivery accepted")],
            notes: [tr(`${timeText(last.at_utc)}에 Microsoft 365가 ${last.recipient_masked || "-"} 앞 시험 메일을 접수했습니다. 받은 편지함에서 도착을 확인하세요.`, `Microsoft 365 accepted a test mail to ${last.recipient_masked || "-"} at ${timeText(last.at_utc)}. Check the inbox for delivery.`), ...notes],
          };
        }
        if (last) return { badge: ["sec", tr("시험 발송 실패", "Test mail failed")], notes: [`${timeText(last.at_utc)}: ${codeText(last.code)}`, ...notes] };
        return {
          badge: ["sre", tr("시험 메일 필요", "Test mail needed")],
          notes: [result
            ? tr("로그인은 정상입니다. 사서함 발송 권한은 시험 메일로만 확인할 수 있습니다.", "Sign-in works. Only a test mail can confirm the mailbox permission.")
            : tr("시험 메일을 보내 발송되는지 확인하세요.", "Send a test mail to confirm that mail goes out."), ...notes],
        };
      }
      /** The same for alert mail, which Core sends with its own identity. */
      function alertOutcome(result, extraNote) {
        const core = result?.core;
        if (!core) return { badge: ["neutral", tr("점검 안 함", "Not checked")], notes: [tr("'다시 점검'을 누르면 확인합니다.", "Press Check again to check it.")] };
        if (core.availability !== "live") return { badge: ["neutral", tr("확인 못 함", "Not confirmed")], notes: [codeText(core.availability)] };
        const failed = problemOf(core.check?.steps, "failed");
        const warning = problemOf(core.check?.steps, "warning");
        const notes = [];
        let badge = ["live", tr("로그인 정상", "Sign-in works")];
        if (warning) badge = ["sre", tr("주의", "Warning")];
        if (core.check?.has_recipient === false) {
          badge = ["sre", tr("받는 주소 없음", "No recipient")];
          notes.push(tr("알림 메일을 받을 주소가 없어 발송되지 않습니다. 이 화면의 알림 이메일을 지정하거나 Core 배포에 FDAI_ALERT_EMAIL_TO를 설정하세요.", "No address receives alert mail, so none is sent. Set the alert email on this screen, or FDAI_ALERT_EMAIL_TO in the Core deployment."));
        }
        if (core.check?.uses_relay) {
          badge = ["neutral", tr("중계 주소 사용", "Uses a relay")];
          notes.push(tr("Core는 지금 배포에 설정된 중계 주소(FDAI_EMAIL_WEBHOOK_URL)로 알림 메일을 보냅니다. Microsoft 365로 바꾸려면 Core 배포에서 이 변수를 제거하세요.", "Core now sends alert mail through the relay set in its deployment (FDAI_EMAIL_WEBHOOK_URL). To use Microsoft 365, remove that variable from the Core deployment."));
        }
        if (failed) badge = ["sec", tr("연결 안 됨", "Not connected")];
        if (failed || warning) notes.push(codeText((failed || warning).code));
        if (extraNote) notes.push(extraNote);
        if (!notes.length) notes.push(tr("실제 발송은 첫 알림 메일이 나갈 때 확인됩니다.", "Sending is confirmed when the first alert mail goes out."));
        return { badge, notes };
      }
      function outcomeList(report, alert) {
        const row = (name, outcome) => el("li", {},
          el("strong", { text: name }),
          el("div", { cls: "gm-outcome" }, mm.badge(...outcome.badge), ...outcome.notes.map((text) => el("p", { cls: "mm-muted", text }))));
        return el("ul", { cls: "mm-list" }, row(tr("보고서 메일", "Report mail"), report), row(tr("알림 메일", "Alert mail"), alert));
      }
      function resultView() {
        const result = shownCheck();
        if (!current || unreadable() || isIdle() || (editing && !result)) return [];
        // A mistyped value is about the form, not about either service.
        const input = problemOf(result?.steps, "failed");
        if (input?.id === "settings") return [el("p", { text: codeText(input.code) })];
        const identityNote = !isOther() && coreIdentity()
          ? tr("Core는 콘솔과 다른 관리 ID를 사용합니다. 시험 메일은 콘솔의 권한만 확인하므로 사서함 권한 단계의 명령을 Core의 관리 ID로도 실행하세요.", "Core uses a different managed identity from the console. A test mail proves only the console's permission, so also run the mailbox permission command for Core's identity.")
          : "";
        const list = outcomeList(reportOutcome(result, editing ? null : current.last_test), alertOutcome(result, identityNote));
        if (!result) return [list];
        const coreSteps = result.core?.check?.steps;
        return [list, el("details", {},
          el("summary", { text: tr("점검 항목 자세히", "Check details") }),
          el("div", { cls: "mm-stack" },
            el("h4", { text: tr("보고서 메일 (콘솔)", "Report mail (console)") }),
            stepList(result.steps, tr("콘솔의 관리 ID", "Console managed identity")),
            coreSteps ? el("h4", { text: tr("알림 메일 (Core)", "Alert mail (Core)") }) : null,
            coreSteps ? stepList(coreSteps, tr("Core의 관리 ID", "Core managed identity")) : null))];
      }

      /** Only plain values reach a command, so a copied command never carries unexpected syntax. */
      function safe(value, pattern, placeholder) {
        return pattern.test(value || "") ? value : `<${placeholder}>`;
      }
      /** Reads and clears the answer that RETURN_PATH put in the address, before the page shows it. */
      function takeApproval() {
        const loaded = performance.getEntriesByType("navigation")[0]?.name || location.href;
        const query = new URLSearchParams(location.search || new URL(loaded, location.href).search);
        if (location.pathname !== CARD_PATH || !query.has("mail_approval")) return null;
        let asked = null;
        try {
          asked = JSON.parse(sessionStorage.getItem(APPROVAL_KEY) || "null");
          sessionStorage.removeItem(APPROVAL_KEY);
        } catch (_e) {
          // Without the stored request the answer cannot be matched and is not used.
        }
        history.replaceState(null, "", `${CARD_PATH}#slGraphMailCard`);
        if (!asked?.state || asked.state !== query.get("mail_state")) return { error: "approval_not_matched" };
        const tenant = query.get("mail_tenant") || "";
        const error = query.get("mail_approval") !== "done" ? "approval_refused" : GUID.test(tenant) ? "" : "approval_not_matched";
        return { error, sender: asked.sender, client_id: asked.client_id, tenant_id: tenant };
      }
      /** Opens Microsoft's own approval page. The administrator signs in there, never here. */
      function askApproval() {
        const form = formValues();
        const state = crypto.randomUUID();
        try {
          sessionStorage.setItem(APPROVAL_KEY, JSON.stringify({ state, sender: form.sender, client_id: form.client_id }));
        } catch (_e) {
          message = () => tr("브라우저 저장소를 쓸 수 없어 승인 결과를 받을 수 없습니다. 2단계의 명령을 사용하세요.", "The browser storage is not available, so the approval cannot be received. Use the command in step 2.");
          render();
          return;
        }
        const tenant = GUID.test(form.tenant_id) ? form.tenant_id : form.sender.split("@")[1];
        const query = new URLSearchParams({
          client_id: form.client_id,
          // Microsoft needs one permission to ask for. This one only lets a person sign in to the app.
          scope: "https://graph.microsoft.com/User.Read",
          redirect_uri: location.origin + RETURN_PATH,
          state,
        });
        location.assign(`https://login.microsoftonline.com/${encodeURIComponent(tenant)}/v2.0/adminconsent?${query}`);
      }

      const signIn = (result) => (result?.steps || []).find((s) => s.id === "m365_sign_in");
      const isTrustProblem = (code) => /aadsts_(?:70021|700211|700212|700213)$/.test(code || "");
      const isNotApproved = (code) => /aadsts_(?:700016|7000229)$/.test(code || "");
      /** Commands stay closed: the buttons are the normal way, and most installations never need them. */
      function commands(key, label, text) {
        const node = el("details", { open: openCommands.has(key) }, el("summary", { text: label }), mm.codeBlock(text));
        node.addEventListener("toggle", () => {
          if (node.open) openCommands.add(key);
          else openCommands.delete(key);
          if (node.open) fillIdentities();
        });
        return node;
      }
      function appStep(form, result) {
        const known = GUID.test(form.client_id);
        // Either service can be the one that the app does not trust.
        const ownBroken = isTrustProblem(signIn(result)?.code);
        const coreBroken = isTrustProblem(signIn(result?.core?.check)?.code);
        const broken = ownBroken || coreBroken;
        const prepared = known && form.client_id.toLowerCase() === current?.prepared_app_id;
        const identity = identities.console;
        const core = coreIdentity();
        const hint = tr("관리 ID의 개체 ID", "managed identity object ID");
        const credential = (name, who) => `az ad app federated-credential create --id "$APP_ID" --parameters '${JSON.stringify({
          name,
          issuer: `https://login.microsoftonline.com/${safe(identity?.tenant_id, GUID, tr("Azure 테넌트 ID", "Azure tenant ID"))}/v2.0`,
          subject: safe(who?.object_id, GUID, hint),
          audiences: ["api://AzureADTokenExchange"],
        })}'`;
        const back = `"${safe(location.origin, PLAIN_ORIGIN, tr("콘솔 주소", "console address"))}${RETURN_PATH}"`;
        const script = [
          `az login --tenant "${safe(identity?.tenant_id, GUID, tr("Azure 테넌트 ID", "Azure tenant ID"))}"`,
          ...(known
            ? [`APP_ID="${form.client_id}"`, `az ad app update --id "$APP_ID" --web-redirect-uris $(az ad app show --id "$APP_ID" --query "web.redirectUris[]" -o tsv) ${back}`]
            : [`APP_ID=$(az ad app create --display-name fdai-mail --sign-in-audience AzureADMultipleOrgs --web-redirect-uris ${back} --query appId -o tsv)`]),
          ...(!known || ownBroken ? [credential("fdai-console", identity)] : []),
          ...(core && (!known || coreBroken) ? [credential("fdai-core", core)] : []),
          'echo "$APP_ID"',
        ].join("\n");
        const unknown = identitiesAsked && !identity?.object_id
          ? el("p", { cls: "mm-muted", text: tr("이 콘솔의 관리 ID를 확인하지 못해 명령에 <자리 표시>를 남겼습니다. Azure에 배포된 콘솔에서 열면 자동으로 채워집니다.", "This console's managed identity is not known, so the command keeps <placeholders>. They are filled in when you open this on a console deployed in Azure.") })
          : null;
        const text = broken ? tr(`앱이 ${ownBroken ? "콘솔" : "Core"}의 관리 ID를 신뢰하지 않습니다. FDAI를 다시 업데이트하거나 아래 명령을 실행하세요.`, `The app does not trust the managed identity of ${ownBroken ? "the console" : "Core"}. Update FDAI again, or run the command below.`)
          : prepared ? tr("배포할 때 자동으로 준비했습니다.", "Prepared automatically by the deployment.")
            : known ? tr("입력한 앱을 사용합니다. 승인 화면에서 AADSTS50011 오류가 나오면 아래 명령으로 이 콘솔의 주소를 등록하세요.", "Uses the application you entered. If the approval page shows AADSTS50011, register this console's address with the command below.")
              : tr("FDAI를 업데이트하면 자동으로 준비됩니다. 지금 준비하려면 아래 명령을 실행하고, 출력된 앱 ID를 '테넌트 ID와 앱 ID 직접 입력'에 넣으세요.", "The next FDAI update prepares it automatically. To do it now, run the command below and put the printed application ID under Enter the tenant and application IDs.");
        return {
          title: tr("앱 준비", "Prepare the app"),
          state: broken ? ["sec", tr("확인 필요", "Needs attention")] : known ? ["live", tr("완료", "Done")] : ["sre", tr("필요", "Needed")],
          body: [
            el("p", { cls: "mm-muted", text }),
            prepared && !broken ? null : commands("app", known ? tr("앱을 고치는 명령", "Command that corrects the app") : tr("지금 직접 준비하는 명령", "Command to prepare it now"), script),
            openCommands.has("app") ? unknown : null,
          ],
        };
      }
      function approvalStep(form, result) {
        const found = signIn(result);
        const done = found?.status === "passed";
        const ready = GUID.test(form.client_id) && PLAIN_ADDRESS.test(form.sender);
        const failed = found?.status === "failed" && !isTrustProblem(found.code) && !isNotApproved(found.code);
        const state = done ? ["live", tr("승인됨", "Approved")]
          : busy === "approval" ? ["sre", tr("반영 확인 중", "Waiting for Microsoft")]
            : failed ? ["sec", tr("실패", "Failed")]
              : ready ? ["sre", tr("승인 필요", "Approval needed")] : ["neutral", tr("대기", "Waiting")];
        const title = tr("Microsoft 365 관리자 승인", "Microsoft 365 administrator approval");
        if (done) return { title, state, body: [] };
        if (busy === "approval") {
          return { title, state, body: [el("p", { cls: "mm-muted", text: tr("Microsoft 365에 반영되면 자동으로 다음 단계가 열립니다. 최대 1분 정도 확인합니다.", "The next step opens by itself once Microsoft 365 has applied the approval. This checks for about a minute.") })] };
        }
        const text = failed ? codeText(found.code)
          : !GUID.test(form.client_id) ? tr("1단계를 마치면 승인할 수 있습니다.", "Available after step 1.")
            : !ready ? tr("먼저 발신 주소를 입력하세요.", "Enter the sender address first.")
              : tr("Microsoft 화면에서 Microsoft 365 관리자로 로그인해 승인하면 이 화면으로 돌아옵니다. 로그인 정보는 FDAI에 전달되지 않습니다.", "Sign in as a Microsoft 365 administrator on Microsoft's page and approve. You then return here. FDAI never receives the sign-in.");
        const app = safe(form.client_id, GUID, tr("1단계의 앱 ID", "application ID from step 1"));
        return {
          title,
          state,
          body: [
            el("p", { cls: "mm-muted", text }),
            el("button", { type: "button", cls: "cs-btn cs-btn-sm cs-btn-accent", id: "slGraphMailApprove", "data-action-surface": "none", disabled: !ready || Boolean(busy), text: tr("관리자 승인 받기", "Get administrator approval"), on: { click: askApproval } }),
            ready ? commands("approval", tr("버튼 대신 쓰는 명령", "Command to use instead of the button"), [
              `az login --tenant "${safe(form.tenant_id, GUID, tr("Microsoft 365 테넌트 ID", "Microsoft 365 tenant ID"))}" --allow-no-subscriptions`,
              `az ad sp create --id "${app}"`,
            ].join("\n")) : null,
          ],
        };
      }
      function mailboxStep(form, result) {
        const other = isOther();
        const core = coreIdentity();
        const signedIn = result?.m365_app?.object_id;
        const sender = safe(form.sender, PLAIN_ADDRESS, tr("발신 주소", "sender address"));
        const title = tr("발신 사서함 권한", "Sender mailbox permission");
        if (other && !signedIn) {
          return {
            title,
            state: ["neutral", tr("대기", "Waiting")],
            body: [el("p", { cls: "mm-muted", text: editing
              ? tr("2단계를 마치면 실행할 명령이 여기에 표시됩니다.", "The command appears here after step 2.")
              : tr("'다시 점검'을 누르면 실행할 명령이 표시됩니다.", "Press Check again to see the command.") })],
          };
        }
        const clientHint = tr("관리 ID의 클라이언트 ID", "managed identity client ID");
        const objectHint = tr("관리 ID의 개체 ID", "managed identity object ID");
        // In another tenant both services sign in as one app. Otherwise each identity needs the grant.
        const senders = other
          ? [{ name: "fdai-mail", app: safe(form.client_id, GUID, clientHint), principal: safe(signedIn, GUID, objectHint) }]
          : [["fdai-mail", identities.console], ...(core ? [["fdai-core-mail", core]] : [])].map(([name, who]) => ({
            name,
            app: safe(who?.client_id, GUID, clientHint),
            principal: safe(who?.object_id, GUID, objectHint),
          }));
        const exchange = [
          "Connect-ExchangeOnline",
          `New-ManagementScope -Name "fdai-mail-sender" -RecipientRestrictionFilter "EmailAddresses -eq '${sender}'"`,
          ...senders.flatMap((one) => [
            `New-ServicePrincipal -AppId "${one.app}" -ObjectId "${one.principal}" -DisplayName "${one.name}"`,
            `New-ManagementRoleAssignment -App "${one.principal}" -Role "Application Mail.Send" -CustomResourceScope "fdai-mail-sender"`,
            `Test-ServicePrincipalAuthorization -Identity "${one.app}" -Resource "${sender}"`,
          ]),
        ].join("\n");
        return {
          title,
          state: ["sre", tr("명령 실행 필요", "Run the command")],
          body: [
            el("p", { cls: "mm-muted", text: tr("Exchange 관리자가 Exchange Online PowerShell에 한 번 붙여넣습니다. 이 사서함으로만 보낼 수 있게 제한합니다. 마지막 결과의 InScope가 True면 완료입니다.", "An Exchange administrator pastes this once into Exchange Online PowerShell. It allows sending only as this mailbox. It is done when the last result shows InScope True.") }),
            mm.codeBlock(exchange),
            el("p", { cls: "mm-muted", text: tr("반영까지 30분에서 2시간이 걸릴 수 있습니다. 그 뒤 시험 메일로 확인하세요. Entra ID에서 Mail.Send 권한은 부여하지 마세요. 모든 사서함에 적용됩니다.", "It can take 30 minutes to 2 hours to apply. Then confirm with a test mail. Do not grant Mail.Send in Entra ID, because that covers every mailbox.") }),
          ],
        };
      }
      function stepsView() {
        const form = formValues();
        const result = shownCheck();
        const steps = isOther()
          ? [appStep(form, result), approvalStep(form, result), mailboxStep(form, result)]
          : [mailboxStep(form, result)];
        return steps.map((one) => el("li", {},
          el("div", { cls: "gm-step-head" }, el("strong", { text: one.title }), mm.badge(...one.state)),
          ...one.body));
      }

      function renderControls() {
        const readOnly = current?.db_writes_allowed === false;
        const saved = current?.connection;
        const showForm = Boolean(current) && editing && !(unreadable() && !isDirty());
        const showSaved = Boolean(saved) && !editing && !unreadable();
        const failed = shownCheck()?.result === "failed";
        // The steps stay until a test mail was accepted, and return when something they set up breaks.
        const showSteps = showForm || (showSaved && !isIdle() && (failed || shownCheck()?.core?.check?.result === "failed" || !current.last_test?.accepted));
        $("slGraphMailForm").hidden = !showForm && !showSteps;
        $("slGraphMailInputs").hidden = !showForm;
        $("slGraphMailActions").hidden = !showForm;
        $("slGraphMailSummary").hidden = !showSaved;
        $("slGraphMailTestArea").hidden = !showSaved || isIdle();
        $("slGraphMailManual").hidden = !isOther();
        $("slGraphMailConnect").disabled = Boolean(busy) || !field("slGraphMailSender");
        $("slGraphMailForce").hidden = !failed || readOnly || !(isDirty() || isIdle());
        $("slGraphMailCancel").hidden = !saved;
        $("slGraphMailRemove").hidden = current?.source !== "saved" || readOnly;
        ["Force", "Cancel", "Remove", "Recheck", "Edit", "Test"].forEach((name) => { $(`slGraphMail${name}`).disabled = Boolean(busy); });
        $("slGraphMailTest").classList.toggle("cs-btn-accent", !current?.last_test?.accepted);
        $("slGraphMailSavedSender").textContent = saved?.sender || "";
      }
      function renderMessage() {
        const node = $("slGraphMailMessage");
        const text = message ? message() : "";
        if (node.textContent !== text) node.textContent = text;
      }
      function renderResult() {
        const open = $("slGraphMailResult").querySelector("details")?.open;
        $("slGraphMailResult").replaceChildren(...resultView());
        const details = $("slGraphMailResult").querySelector("details");
        if (details) details.open = Boolean(open);
      }
      function renderSteps() {
        const focused = $("slGraphMailSteps").contains(document.activeElement) ? document.activeElement.id : "";
        $("slGraphMailSteps").replaceChildren(...stepsView());
        if (focused) $(focused)?.focus({ preventScroll: true });
      }
      function render() {
        const labels = {
          slGraphMailTitle: tr("메일 발송 (Microsoft 365)", "Mail (Microsoft 365)"),
          slGraphMailDesc: tr("보고서와 운영 알림을 보낼 Microsoft 365 사서함을 연결합니다. 비밀번호나 키는 저장하지 않습니다.", "Connects the Microsoft 365 mailbox that sends reports and operational alerts. No password or key is stored."),
          slGraphMailSavedPlace: current?.mode === "same_tenant" ? tr("Azure와 같은 테넌트의 Microsoft 365", "Microsoft 365 in the same tenant as Azure") : tr("Azure와 다른 테넌트의 Microsoft 365", "Microsoft 365 in a different tenant from Azure"),
          slGraphMailRecheck: busy === "check" ? tr("점검 중", "Checking") : tr("다시 점검", "Check again"),
          slGraphMailEdit: tr("연결 변경", "Change connection"),
          slGraphMailSenderLabel: tr("발신 주소", "Sender address"),
          slGraphMailOtherLabel: tr("Microsoft 365가 Azure와 다른 테넌트에 있습니다", "Microsoft 365 is in a different tenant from Azure"),
          slGraphMailTenantLabel: tr("Microsoft 365 테넌트 ID", "Microsoft 365 tenant ID"),
          slGraphMailClientLabel: tr("앱(클라이언트) ID", "Application (client) ID"),
          slGraphMailConnect: busy === "check" ? tr("점검 중", "Checking") : busy === "save" ? tr("저장 중", "Saving")
            : current?.db_writes_allowed === false ? tr("연결 점검", "Check connection") : tr("점검하고 저장", "Check and save"),
          slGraphMailForce: tr("점검 결과와 관계없이 저장", "Save anyway"),
          slGraphMailCancel: tr("취소", "Cancel"),
          slGraphMailRemove: tr("연결 삭제", "Remove connection"),
          slGraphMailRecipientLabel: tr("시험 메일 받는 주소", "Test mail recipient"),
          slGraphMailTest: busy === "test" ? tr("보내는 중", "Sending") : tr("시험 메일 보내기", "Send test mail"),
          slGraphMailTestHint: tr("실제 메일 한 통을 보냅니다. 비워 두면 발신 주소로 보냅니다.", "Sends one real mail. Leave empty to send it to the sender address."),
          slGraphMailManualTitle: tr("테넌트 ID와 앱 ID 직접 입력", "Enter the tenant and application IDs"),
        };
        Object.entries(labels).forEach(([id, text]) => { $(id).textContent = text; });
        mm.setBadge($("slGraphMailBadge"), ...badgeMeta());
        if (current) window.fdaiPeoplePanels.set("graph-mail", { badge: badgeMeta(), sender: current.connection?.sender || "", trouble: unreadable() });
        $("slGraphMailStatus").replaceChildren(...statusView());
        renderResult();
        renderControls();
        renderMessage();
        renderSteps();
      }

      async function send(path, method, body) {
        const res = await fetch(API + path, {
          method,
          credentials: "same-origin",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify(body),
        });
        const data = await res.json().catch(() => null);
        if (!res.ok || !data) throw new Error(String(data?.error || `http_${res.status}`));
        return data;
      }
      /** Runs one request at a time and always leaves the buttons usable again. */
      async function run(name, work) {
        if (busy) return;
        busy = name;
        message = null;
        render();
        try {
          await work();
        } catch (err) {
          const code = err instanceof TypeError ? "request_failed" : err?.message;
          message = () => codeText(code);
        }
        busy = "";
        render();
      }
      async function requestCheck() {
        const values = formValues();
        const key = formKey();
        const result = await send("/check", "POST", values);
        check = result;
        checkedFor = key;
        keepIdentities(result);
        return result;
      }
      function keepIdentities(result) {
        identitiesAsked = true;
        identities = {
          console: result.identity?.object_id ? result.identity : identities.console,
          core: result.core?.check?.identity?.object_id ? result.core.check.identity : identities.core,
        };
      }
      async function store() {
        if (isDirty() || isIdle() || current?.source !== "saved") {
          busy = "save";
          render();
          current = await send("", "PATCH", formValues());
          fillForm();
          window.dispatchEvent(new CustomEvent("fdai:mail-connection", { detail: "graph" }));
        }
        editing = false;
      }
      const connect = () => run("check", async () => {
        const result = await requestCheck();
        if (result.result !== "ready_for_test_mail") {
          message = current?.db_writes_allowed === false
            ? () => tr("연결되지 않았습니다. 아래 원인을 확인하세요.", "Not connected. See the reason below.")
            : () => tr("연결되지 않아 저장하지 않았습니다. 아래 원인을 확인하세요.", "Not connected, so nothing was saved. See the reason below.");
          return;
        }
        if (current?.db_writes_allowed === false) return;
        await store();
        message = () => tr("연결하고 저장했습니다. 사서함 권한을 부여한 뒤 시험 메일로 확인하세요.", "Connected and saved. Allow the sender mailbox, then confirm with a test mail.");
      }).then(focusAfterSave);
      const forceSave = () => run("save", async () => {
        await store();
        message = () => tr("저장했지만 연결은 확인되지 않았습니다.", "Saved, but the connection is not confirmed.");
      }).then(focusAfterSave);
      function focusAfterSave() {
        if (!editing && !$("slGraphMailSummary").hidden) $("slGraphMailEdit").focus({ preventScroll: true });
      }
      function edit() {
        editing = true;
        message = null;
        render();
        $("slGraphMailSender").focus();
      }
      function cancel() {
        editing = false;
        message = null;
        fillForm();
        render();
        $("slGraphMailEdit").focus({ preventScroll: true });
      }
      /** The commands need both managed identities, which only a check can name. */
      async function fillIdentities() {
        if (identitiesAsked || busy) return;
        identitiesAsked = true;
        try {
          keepIdentities(await send("/check", "POST", formValues()));
        } catch (_e) {
          // The commands keep their placeholders and the note above them says why.
        }
        renderSteps();
      }
      /** Checks until Microsoft 365 knows the app: a new approval is not visible everywhere at once. */
      const followApproval = () => run("approval", async () => {
        const answer = approval;
        approval = null;
        if (answer.error) {
          message = () => (answer.error === "approval_refused"
            ? tr("승인되지 않았습니다. Microsoft 365 관리자 계정으로 다시 시도하세요.", "Not approved. Try again with a Microsoft 365 administrator account.")
            : tr("이 화면에서 시작한 승인이 아니어서 결과를 사용하지 않았습니다. '관리자 승인 받기'를 다시 누르세요.", "This approval did not start on this screen, so its result was not used. Press Get administrator approval again."));
          return;
        }
        message = () => tr("승인을 받았습니다. Microsoft 365에 반영되는지 확인하고 있습니다.", "Approved. Checking that Microsoft 365 has applied it.");
        const key = formKey();
        for (let left = APPROVAL_TRIES; left > 0; left -= 1) {
          renderMessage();
          const result = await requestCheck();
          if (formKey() !== key) return;
          if (result.result === "ready_for_test_mail") {
            message = () => tr("승인을 확인했습니다. '점검하고 저장'을 누른 뒤 3단계를 진행하세요.", "The approval works. Press Check and save, then continue with step 3.");
            return;
          }
          if (!isNotApproved(signIn(result)?.code)) {
            message = () => tr("승인은 받았지만 아직 연결되지 않았습니다. 아래 원인을 확인하세요.", "Approved, but not connected yet. See the reason below.");
            return;
          }
          if (left > 1) await new Promise((done) => window.setTimeout(done, APPROVAL_WAIT_MS));
        }
        message = () => tr("승인이 아직 반영되지 않았습니다. 몇 분 뒤 '점검하고 저장'을 누르세요.", "The approval is not visible yet. Press Check and save in a few minutes.");
      });
      function applyApproval() {
        if (!approval) return;
        editing = true;
        $("slGraphMailOther").checked = true;
        if (approval.sender) $("slGraphMailSender").value = approval.sender;
        if (approval.client_id) $("slGraphMailClient").value = approval.client_id;
        if (approval.tenant_id) $("slGraphMailTenant").value = approval.tenant_id;
        followApproval();
      }
      const remove = () => {
        const question = tr("저장한 메일 연결을 삭제할까요? 예약된 보고서와 알림 메일이 이 사서함으로 발송되지 않습니다.", "Remove the saved mail connection? Scheduled report and alert mail will no longer be sent from this mailbox.");
        if (!window.confirm(question)) return;
        run("save", async () => {
          current = await send("", "PATCH", { remove: true });
          window.dispatchEvent(new CustomEvent("fdai:mail-connection", { detail: "graph" }));
          check = null;
          editing = !current.connection;
          fillForm();
          message = () => tr("저장한 연결을 삭제했습니다.", "The saved connection was removed.");
        });
      };
      const recheck = () => run("check", async () => { await requestCheck(); });
      const testMail = () => run("test", async () => {
        const data = await send("/test-mail", "POST", { recipient: field("slGraphMailRecipient"), transport: "graph_mail" });
        current = { ...current, last_test: data.last_test };
      });

      async function hydrate() {
        const keepForm = editing && isDirty();
        try {
          current = await mm.getJson(API);
          if (!keepForm) {
            fillForm();
            editing = !current.connection;
          }
        } catch (_e) {
          current = { request_failed: true };
        }
        render();
        applyApproval();
      }

      // The sign-in part of the same card (14-mail-sign-in.js) reports the same outcomes.
      window.fdaiGraphMail = { alertOutcome, approvalReturned: Boolean(approval), codeText, outcomeList, reportOutcome };

      mm.onReady(() => {
        if (!$("slGraphMailCard")) return;
        window.addEventListener("fdai:mail-connection", (ev) => { if (ev.detail !== "graph") hydrate(); });
        const visible = () => !$("slGraphMailCard").closest(".panel-view")?.hidden;
        const changed = () => {
          message = null;
          render();
        };
        $("slGraphMailForm").addEventListener("submit", (ev) => {
          ev.preventDefault();
          connect();
        });
        ["slGraphMailSender", "slGraphMailTenant", "slGraphMailClient"].forEach((id) => $(id).addEventListener("input", changed));
        $("slGraphMailOther").addEventListener("change", () => {
          changed();
          // Without another tenant the command names the managed identities, which only a check knows.
          if (!isOther()) fillIdentities();
        });
        $("slGraphMailForce").addEventListener("click", forceSave);
        $("slGraphMailCancel").addEventListener("click", cancel);
        $("slGraphMailEdit").addEventListener("click", edit);
        $("slGraphMailRecheck").addEventListener("click", recheck);
        $("slGraphMailRemove").addEventListener("click", remove);
        $("slGraphMailTest").addEventListener("click", testMail);
        window.addEventListener("fdai:locale-change", render);
        window.addEventListener("hashchange", openFromHash);
        window.addEventListener("fdai:panelchange", (ev) => {
          if (ev?.detail?.panelId === "settings-integrations") hydrate().then(openFromHash);
        });
        render();
        if (visible()) hydrate().then(openFromHash);
      });
    })();
